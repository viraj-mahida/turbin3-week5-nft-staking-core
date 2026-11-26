//! Helpers shared by the staking instructions: reading the staking attributes
//! of an asset, reward maths and the collection-level `total_staked` counter.

use anchor_lang::prelude::*;
use mpl_core::{
    accounts::{BaseAssetV1, BaseCollectionV1},
    fetch_plugin,
    instructions::{AddCollectionPluginV1CpiBuilder, UpdateCollectionPluginV1CpiBuilder},
    types::{Attribute, Attributes, Plugin, PluginAuthority, PluginType},
};

use crate::errors::StakingError;

pub const SECONDS_PER_DAY: i64 = 86_400;

pub const STAKED: &str = "staked";
pub const STAKED_AT: &str = "staked_at";
pub const CLAIMED_AT: &str = "claimed_at";
pub const TOTAL_STAKED: &str = "total_staked";

/// Staking attributes of a staked asset.
pub struct StakeInfo {
    /// The asset's full attribute list, so callers can rewrite it.
    pub attributes: Vec<Attribute>,
    /// When the asset was staked. The freeze period counts from here.
    pub staked_at: i64,
    /// Rewards are paid from here. Starts at `staked_at` and moves forward
    /// on every claim.
    pub claimed_at: i64,
}

/// Reads the staking attributes and fails with `NotStaked` unless the asset
/// is currently staked.
pub fn staked_info(nft: &AccountInfo) -> Result<StakeInfo> {
    let (_, attributes, _) = fetch_plugin::<BaseAssetV1, Attributes>(nft, PluginType::Attributes)
        .map_err(|_| StakingError::NotStaked)?;
    let attributes = attributes.attribute_list;
    let value = |key: &str| {
        attributes
            .iter()
            .find(|a| a.key == key)
            .map(|a| a.value.clone())
    };
    require!(
        value(STAKED).as_deref() == Some("true"),
        StakingError::NotStaked
    );
    let parse = |v: String| v.parse::<i64>().map_err(|_| StakingError::InvalidTimestamp);
    let staked_at = parse(value(STAKED_AT).ok_or(StakingError::InvalidTimestamp)?)?;
    // Assets staked before `claimed_at` existed have never claimed.
    let claimed_at = match value(CLAIMED_AT) {
        Some(v) => parse(v)?,
        None => staked_at,
    };
    Ok(StakeInfo {
        attributes,
        staked_at,
        claimed_at,
    })
}

/// Full days between `from` and `now`.
pub fn full_days(from: i64, now: i64) -> Result<i64> {
    let elapsed = now
        .checked_sub(from)
        .ok_or(StakingError::InvalidTimestamp)?;
    require!(elapsed >= 0, StakingError::InvalidTimestamp);
    Ok(elapsed / SECONDS_PER_DAY)
}

/// `days * points_per_stake`.
pub fn rewards_for(days: i64, points_per_stake: u32) -> Result<u64> {
    (days as u64)
        .checked_mul(points_per_stake as u64)
        .ok_or(StakingError::Overflow.into())
}

/// Fails unless the asset has been staked for at least `freeze_period` full
/// days (and at least one).
pub fn require_freeze_period(staked_at: i64, now: i64, freeze_period: u8) -> Result<()> {
    let days = full_days(staked_at, now)?;
    require!(days > 0, StakingError::FreezePeriodNotElapsed);
    require!(
        days >= freeze_period as i64,
        StakingError::FreezePeriodNotElapsed
    );
    Ok(())
}

/// Returns `attributes` with `key` set to `value` (added if missing).
pub fn with_attribute(mut attributes: Vec<Attribute>, key: &str, value: String) -> Vec<Attribute> {
    match attributes.iter_mut().find(|a| a.key == key) {
        Some(attribute) => attribute.value = value,
        None => attributes.push(Attribute {
            key: key.to_string(),
            value,
        }),
    }
    attributes
}

/// The collection's `Attributes` plugin, holding `total_staked = "0"`.
pub fn initial_collection_attributes() -> Plugin {
    Plugin::Attributes(Attributes {
        attribute_list: vec![Attribute {
            key: TOTAL_STAKED.to_string(),
            value: "0".to_string(),
        }],
    })
}

/// Adds `delta` (+1 on stake, -1 on unstake or burn) to the `total_staked`
/// attribute on the collection, signed by the update authority PDA.
pub fn update_total_staked<'info>(
    delta: i64,
    collection: &AccountInfo<'info>,
    payer: &AccountInfo<'info>,
    update_authority: &AccountInfo<'info>,
    system_program: &AccountInfo<'info>,
    mpl_core_program: &AccountInfo<'info>,
    signer_seeds: &[&[u8]],
) -> Result<u64> {
    match fetch_plugin::<BaseCollectionV1, Attributes>(collection, PluginType::Attributes) {
        Ok((_, attributes, _)) => {
            let current = attributes
                .attribute_list
                .iter()
                .find(|a| a.key == TOTAL_STAKED)
                .map(|a| a.value.parse::<u64>())
                .transpose()
                .map_err(|_| StakingError::InvalidCollectionStats)?
                .unwrap_or(0);
            let next = current
                .checked_add_signed(delta)
                .ok_or(StakingError::InvalidCollectionStats)?;
            let attribute_list =
                with_attribute(attributes.attribute_list, TOTAL_STAKED, next.to_string());
            UpdateCollectionPluginV1CpiBuilder::new(mpl_core_program)
                .collection(collection)
                .payer(payer)
                .authority(Some(update_authority))
                .system_program(system_program)
                .plugin(Plugin::Attributes(Attributes { attribute_list }))
                .invoke_signed(&[signer_seeds])?;
            Ok(next)
        }
        Err(_) => {
            // Collection created without the counter: start it now.
            let next = 0u64
                .checked_add_signed(delta)
                .ok_or(StakingError::InvalidCollectionStats)?;
            AddCollectionPluginV1CpiBuilder::new(mpl_core_program)
                .collection(collection)
                .payer(payer)
                .authority(Some(update_authority))
                .system_program(system_program)
                .plugin(Plugin::Attributes(Attributes {
                    attribute_list: vec![Attribute {
                        key: TOTAL_STAKED.to_string(),
                        value: next.to_string(),
                    }],
                }))
                .init_authority(PluginAuthority::UpdateAuthority)
                .invoke_signed(&[signer_seeds])?;
            Ok(next)
        }
    }
}
