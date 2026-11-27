//! Task 1.2: burn_staked_nft burns a staked NFT through its BurnDelegate and
//! pays the burn bonus plus accrued rewards.

mod common;

use common::*;
use mpl_core::instructions::{BurnV1Builder, TransferV1Builder};
use nft_staking_core::errors::StakingError;
use solana_sdk::signer::Signer;

const POINTS: u64 = POINTS_PER_STAKE as u64;

#[test]
fn burn_pays_bonus_plus_accrued_rewards_and_destroys_the_asset() {
    let mut h = TestEnv::new();
    let user = h.user();
    let nft = h.mint_nft(&user);
    h.stake(&user, &nft).unwrap();
    assert_eq!(h.collection_account().base.current_size, 1);

    h.warp_days(3);
    h.burn(&user, &nft).unwrap();

    assert_eq!(h.rewards_balance(&user.pubkey()), BURN_BONUS + 3 * POINTS);
    // Metaplex Core leaves a 1-byte tombstone (Key::Uninitialized).
    let account = h.svm.get_account(&nft).unwrap();
    assert_eq!(account.data, vec![0]);
    assert_eq!(h.collection_account().base.current_size, 0);
    assert_eq!(h.total_staked(), 0);
}

#[test]
fn burn_after_a_claim_pays_the_bonus_plus_only_unclaimed_days() {
    let mut h = TestEnv::new();
    let user = h.user();
    let nft = h.mint_nft(&user);
    h.stake(&user, &nft).unwrap();

    h.warp_days(2);
    h.claim(&user, &nft).unwrap();
    h.warp_days(1);
    h.burn(&user, &nft).unwrap();

    assert_eq!(
        h.rewards_balance(&user.pubkey()),
        2 * POINTS + BURN_BONUS + POINTS
    );
}

#[test]
fn burn_when_not_staked_fails() {
    let mut h = TestEnv::new();
    let user = h.user();
    let nft = h.mint_nft(&user);

    assert_staking_error(h.burn(&user, &nft), StakingError::NotStaked);

    h.stake(&user, &nft).unwrap();
    h.warp_days(FREEZE_PERIOD_DAYS as i64);
    h.unstake(&user, &nft).unwrap();
    assert_staking_error(h.burn(&user, &nft), StakingError::NotStaked);
    // Still a live asset.
    assert_eq!(h.asset(&nft).base.owner, user.pubkey());
}

#[test]
fn burn_before_the_freeze_period_fails() {
    let mut h = TestEnv::new();
    let user = h.user();
    let nft = h.mint_nft(&user);
    h.stake(&user, &nft).unwrap();

    h.warp_days(1);
    assert_staking_error(h.burn(&user, &nft), StakingError::FreezePeriodNotElapsed);
    assert!(h.is_frozen(&nft));
}

#[test]
fn burn_by_a_wrong_owner_fails() {
    let mut h = TestEnv::new();
    let (user, stranger) = (h.user(), h.user());
    let nft = h.mint_nft(&user);
    h.stake(&user, &nft).unwrap();
    h.warp_days(3);

    assert_staking_error(h.burn(&stranger, &nft), StakingError::InvalidOwner);
    assert_eq!(h.asset(&nft).base.owner, user.pubkey());
    assert_eq!(h.total_staked(), 1);
}

#[test]
fn a_staked_nft_cannot_be_burned_or_transferred_outside_the_program() {
    let mut h = TestEnv::new();
    let (user, friend) = (h.user(), h.user());
    let nft = h.mint_nft(&user);
    h.stake(&user, &nft).unwrap();
    h.warp_days(3);

    // The owner calls Metaplex Core directly: the frozen FreezeDelegate
    // rejects both.
    let burn = BurnV1Builder::new()
        .asset(nft)
        .collection(Some(h.collection))
        .payer(user.pubkey())
        .instruction();
    assert_rejected_by_freeze(assert_fails(h.send(&[burn], &[&user])));
    let transfer = TransferV1Builder::new()
        .asset(nft)
        .collection(Some(h.collection))
        .payer(user.pubkey())
        .new_owner(friend.pubkey())
        .instruction();
    assert_rejected_by_freeze(assert_fails(h.send(&[transfer], &[&user])));
    assert_eq!(h.asset(&nft).base.owner, user.pubkey());

    // Through the program it thaws first, then burns.
    h.burn(&user, &nft).unwrap();
    assert_eq!(h.svm.get_account(&nft).unwrap().data, vec![0]);
}

#[track_caller]
fn assert_rejected_by_freeze(logs: Vec<String>) {
    assert!(
        logs.iter()
            .any(|l| l.contains("freeze_delegate.rs") && l.ends_with("Reject")),
        "not rejected by the FreezeDelegate:\n{}",
        logs.join("\n")
    );
}
