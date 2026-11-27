//! Staking and unstaking, including the checks the base example already had.

mod common;

use common::*;
use nft_staking_core::errors::StakingError;
use solana_sdk::signer::Signer;

#[test]
fn stake_freezes_the_nft_and_adds_a_burn_delegate() {
    let mut h = TestEnv::new();
    let user = h.user();
    let nft = h.mint_nft(&user);

    h.stake(&user, &nft).unwrap();

    assert_eq!(h.attribute(&nft, "staked").as_deref(), Some("true"));
    let now = h.now().to_string();
    assert_eq!(h.attribute(&nft, "staked_at"), Some(now.clone()));
    assert_eq!(h.attribute(&nft, "claimed_at"), Some(now));
    assert!(h.is_frozen(&nft));
    assert!(h.has_burn_delegate(&nft));
    // Both delegates point at the collection's update authority (the PDA).
    let asset = h.asset(&nft);
    assert_eq!(
        asset.plugin_list.burn_delegate.unwrap().base.authority,
        mpl_core::types::PluginAuthority::UpdateAuthority.into()
    );
}

#[test]
fn stake_rejects_a_wrong_owner_and_a_double_stake() {
    let mut h = TestEnv::new();
    let (user, stranger) = (h.user(), h.user());
    let nft = h.mint_nft(&user);

    assert_staking_error(h.stake(&stranger, &nft), StakingError::InvalidOwner);
    h.stake(&user, &nft).unwrap();
    assert_staking_error(h.stake(&user, &nft), StakingError::AlreadyStaked);
}

#[test]
fn unstake_before_the_freeze_period_fails() {
    let mut h = TestEnv::new();
    let user = h.user();
    let nft = h.mint_nft(&user);
    h.stake(&user, &nft).unwrap();

    assert_staking_error(h.unstake(&user, &nft), StakingError::FreezePeriodNotElapsed);
    h.warp_days(FREEZE_PERIOD_DAYS as i64 - 1);
    assert_staking_error(h.unstake(&user, &nft), StakingError::FreezePeriodNotElapsed);
    assert!(h.is_frozen(&nft));
}

#[test]
fn unstake_by_a_wrong_owner_or_when_not_staked_fails() {
    let mut h = TestEnv::new();
    let (user, stranger) = (h.user(), h.user());
    let nft = h.mint_nft(&user);

    assert_staking_error(h.unstake(&user, &nft), StakingError::NotStaked);
    h.stake(&user, &nft).unwrap();
    h.warp_days(FREEZE_PERIOD_DAYS as i64);
    assert_staking_error(h.unstake(&stranger, &nft), StakingError::InvalidOwner);
}

#[test]
fn unstake_pays_rewards_thaws_and_revokes_the_burn_delegate() {
    let mut h = TestEnv::new();
    let user = h.user();
    let nft = h.mint_nft(&user);
    h.stake(&user, &nft).unwrap();

    h.warp_days(3);
    h.unstake(&user, &nft).unwrap();

    assert_eq!(
        h.rewards_balance(&user.pubkey()),
        3 * POINTS_PER_STAKE as u64
    );
    assert_eq!(h.attribute(&nft, "staked").as_deref(), Some("false"));
    assert_eq!(h.attribute(&nft, "staked_at").as_deref(), Some("0"));
    assert_eq!(h.attribute(&nft, "claimed_at").as_deref(), Some("0"));
    assert!(!h.is_frozen(&nft));
    assert!(!h.has_burn_delegate(&nft));

    // It can be staked again; the delegates come back.
    h.stake(&user, &nft).unwrap();
    assert!(h.is_frozen(&nft));
    assert!(h.has_burn_delegate(&nft));
}
