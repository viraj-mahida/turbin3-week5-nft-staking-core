//! Task 1.3: the `total_staked` Attribute on the Collection account.

mod common;

use common::*;
use nft_staking_core::errors::StakingError;

#[test]
fn a_new_collection_starts_with_total_staked_zero() {
    let h = TestEnv::new();
    assert_eq!(h.total_staked(), 0);
    let collection = h.collection_account();
    assert_eq!(collection.base.update_authority, h.update_authority);
    // Managed by the update authority (the program PDA).
    assert_eq!(
        collection.plugin_list.attributes.unwrap().base.authority,
        mpl_core::types::PluginAuthority::UpdateAuthority.into()
    );
    let config = h.config_account();
    assert_eq!(config.points_per_stake, POINTS_PER_STAKE);
    assert_eq!(config.freeze_period, FREEZE_PERIOD_DAYS);
    assert_eq!(config.burn_bonus, BURN_BONUS);
}

#[test]
fn total_staked_follows_stake_unstake_and_burn() {
    let mut h = TestEnv::new();
    let (alice, bob) = (h.user(), h.user());
    let a1 = h.mint_nft(&alice);
    let a2 = h.mint_nft(&alice);
    let b1 = h.mint_nft(&bob);

    h.stake(&alice, &a1).unwrap();
    assert_eq!(h.total_staked(), 1);
    h.stake(&alice, &a2).unwrap();
    h.stake(&bob, &b1).unwrap();
    assert_eq!(h.total_staked(), 3);

    h.warp_days(FREEZE_PERIOD_DAYS as i64);
    h.claim(&alice, &a1).unwrap();
    assert_eq!(h.total_staked(), 3, "claim doesn't change the count");

    h.unstake(&alice, &a1).unwrap();
    assert_eq!(h.total_staked(), 2);
    h.burn(&bob, &b1).unwrap();
    assert_eq!(h.total_staked(), 1);

    // Re-stake counts again.
    h.stake(&alice, &a1).unwrap();
    assert_eq!(h.total_staked(), 2);
}

#[test]
fn failed_operations_leave_total_staked_unchanged() {
    let mut h = TestEnv::new();
    let (user, stranger) = (h.user(), h.user());
    let nft = h.mint_nft(&user);
    h.stake(&user, &nft).unwrap();

    assert_staking_error(h.stake(&user, &nft), StakingError::AlreadyStaked);
    assert_staking_error(h.unstake(&user, &nft), StakingError::FreezePeriodNotElapsed);
    assert_staking_error(h.burn(&stranger, &nft), StakingError::InvalidOwner);
    assert_eq!(h.total_staked(), 1);
}
