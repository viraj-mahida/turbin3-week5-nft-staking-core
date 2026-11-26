use crate::errors::StakingError;
use crate::instructions::staked_nft::*;
use crate::staking::{
    full_days, rewards_for, staked_info, with_attribute, CLAIMED_AT, SECONDS_PER_DAY,
};
use anchor_lang::prelude::*;

impl<'info> StakedNft<'info> {
    /// Pays the rewards for every full day since the last claim (or the
    /// stake) and leaves the NFT staked and frozen.
    pub fn claim_rewards(&mut self, bumps: &StakedNftBumps) -> Result<()> {
        self.verify()?;

        let collection_key = self.collection.key();
        let signer_seeds: &[&[u8]] = &[
            b"update_authority",
            collection_key.as_ref(),
            &[bumps.update_authority],
        ];

        let now = Clock::get()?.unix_timestamp;
        let info = staked_info(&self.nft.to_account_info())?;

        let days = full_days(info.claimed_at, now)?;
        require!(days > 0, StakingError::NothingToClaim);
        let amount = rewards_for(days, self.config.points_per_stake)?;

        // Move 'claimed_at' forward by the days paid, not to `now`, so the
        // part of a day already accrued is kept for the next claim. Each day
        // can only be paid once. 'staked_at' is untouched, so the freeze
        // period still counts from the original stake.
        let claimed_at = info
            .claimed_at
            .checked_add(
                days.checked_mul(SECONDS_PER_DAY)
                    .ok_or(StakingError::Overflow)?,
            )
            .ok_or(StakingError::Overflow)?;
        let attribute_list = with_attribute(info.attributes, CLAIMED_AT, claimed_at.to_string());
        self.write_attributes(attribute_list, signer_seeds)?;

        self.mint_rewards(amount)
    }
}
