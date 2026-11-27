//! Task 1.1: claim_rewards pays accrued rewards without unstaking.

mod common;

use common::*;
use nft_staking_core::{errors::StakingError, staking::SECONDS_PER_DAY};
use solana_sdk::signer::Signer;

const POINTS: u64 = POINTS_PER_STAKE as u64;

#[test]
fn claim_pays_full_days_and_the_nft_stays_staked_and_frozen() {
    let mut h = TestEnv::new();
    let user = h.user();
    let nft = h.mint_nft(&user);
    h.stake(&user, &nft).unwrap();
    let staked_at = h.now();

    // 3 days and 5 hours: 3 full days are paid.
    h.warp(3 * SECONDS_PER_DAY + 5 * 3600);
    h.claim(&user, &nft).unwrap();

    assert_eq!(h.rewards_balance(&user.pubkey()), 3 * POINTS);
    // Still staked and frozen; the freeze period still counts from staked_at.
    assert_eq!(h.attribute(&nft, "staked").as_deref(), Some("true"));
    assert!(h.is_frozen(&nft));
    assert!(h.has_burn_delegate(&nft));
    assert_eq!(h.attribute(&nft, "staked_at"), Some(staked_at.to_string()));
    // claimed_at moved by exactly the 3 days paid.
    assert_eq!(
        h.attribute(&nft, "claimed_at"),
        Some((staked_at + 3 * SECONDS_PER_DAY).to_string())
    );
    assert_eq!(h.total_staked(), 1);
}

#[test]
fn rewards_cannot_be_claimed_twice() {
    let mut h = TestEnv::new();
    let user = h.user();
    let nft = h.mint_nft(&user);
    h.stake(&user, &nft).unwrap();

    h.warp(2 * SECONDS_PER_DAY + 20 * 3600);
    h.claim(&user, &nft).unwrap();
    assert_eq!(h.rewards_balance(&user.pubkey()), 2 * POINTS);

    // Same moment: nothing left.
    assert_staking_error(h.claim(&user, &nft), StakingError::NothingToClaim);

    // The 20 hours already accrued count towards the next day: 4 more hours
    // complete day 3.
    h.warp(4 * 3600);
    h.claim(&user, &nft).unwrap();
    assert_eq!(h.rewards_balance(&user.pubkey()), 3 * POINTS);
    assert_staking_error(h.claim(&user, &nft), StakingError::NothingToClaim);
}

#[test]
fn claim_before_a_full_day_fails() {
    let mut h = TestEnv::new();
    let user = h.user();
    let nft = h.mint_nft(&user);
    h.stake(&user, &nft).unwrap();

    h.warp(SECONDS_PER_DAY - 1);
    assert_staking_error(h.claim(&user, &nft), StakingError::NothingToClaim);
    assert_eq!(h.rewards_balance(&user.pubkey()), 0);
}

#[test]
fn claim_when_not_staked_fails() {
    let mut h = TestEnv::new();
    let user = h.user();
    let nft = h.mint_nft(&user);

    // Never staked: no staking attributes at all.
    assert_staking_error(h.claim(&user, &nft), StakingError::NotStaked);

    // Staked, then unstaked.
    h.stake(&user, &nft).unwrap();
    h.warp_days(FREEZE_PERIOD_DAYS as i64);
    h.unstake(&user, &nft).unwrap();
    h.warp_days(5);
    assert_staking_error(h.claim(&user, &nft), StakingError::NotStaked);
}

#[test]
fn claim_by_a_wrong_owner_fails() {
    let mut h = TestEnv::new();
    let (user, stranger) = (h.user(), h.user());
    let nft = h.mint_nft(&user);
    h.stake(&user, &nft).unwrap();
    h.warp_days(3);

    assert_staking_error(h.claim(&stranger, &nft), StakingError::InvalidOwner);
    assert_eq!(h.rewards_balance(&stranger.pubkey()), 0);
}

#[test]
fn unstake_after_a_claim_pays_only_the_unclaimed_days() {
    let mut h = TestEnv::new();
    let user = h.user();
    let nft = h.mint_nft(&user);
    h.stake(&user, &nft).unwrap();

    h.warp_days(3);
    h.claim(&user, &nft).unwrap();
    h.warp_days(2);
    h.unstake(&user, &nft).unwrap();

    // 3 days claimed + 2 days on unstake; nothing paid twice.
    assert_eq!(h.rewards_balance(&user.pubkey()), 5 * POINTS);
    assert_eq!(h.rewards_supply(), 5 * POINTS);
}

#[test]
fn claim_does_not_reset_the_freeze_period() {
    let mut h = TestEnv::new();
    let user = h.user();
    let nft = h.mint_nft(&user);
    h.stake(&user, &nft).unwrap();

    // Claim on day 1, unstake allowed on day 2 (freeze period 2 days from the
    // stake, not from the claim).
    h.warp_days(1);
    h.claim(&user, &nft).unwrap();
    h.warp_days(1);
    h.unstake(&user, &nft).unwrap();
    assert_eq!(h.rewards_balance(&user.pubkey()), 2 * POINTS);
}
