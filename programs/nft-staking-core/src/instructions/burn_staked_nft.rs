use crate::errors::StakingError;
use crate::instructions::staked_nft::*;
use crate::staking::{full_days, require_freeze_period, rewards_for, staked_info};
use anchor_lang::prelude::*;
use mpl_core::instructions::BurnV1CpiBuilder;

impl<'info> StakedNft<'info> {
    /// Burns a staked NFT and pays the accrued rewards plus the one-time
    /// burn bonus.
    pub fn burn_staked_nft(&mut self, bumps: &StakedNftBumps) -> Result<()> {
        self.verify()?;

        let collection_key = self.collection.key();
        let signer_seeds: &[&[u8]] = &[
            b"update_authority",
            collection_key.as_ref(),
            &[bumps.update_authority],
        ];

        // Same rules as unstake: staked and past the freeze period
        let now = Clock::get()?.unix_timestamp;
        let info = staked_info(&self.nft.to_account_info())?;
        require_freeze_period(info.staked_at, now, self.config.freeze_period)?;

        let accrued = rewards_for(
            full_days(info.claimed_at, now)?,
            self.config.points_per_stake,
        )?;
        let amount = accrued
            .checked_add(self.config.burn_bonus)
            .ok_or(StakingError::Overflow)?;

        // A frozen asset can't be burned, even by its burn delegate, so thaw
        // it first
        self.set_frozen(false, signer_seeds)?;

        // Burn through the BurnDelegate added at stake time (authority: the
        // update authority PDA)
        BurnV1CpiBuilder::new(&self.mpl_core_program.to_account_info())
            .asset(&self.nft.to_account_info())
            .collection(Some(&self.collection.to_account_info()))
            .payer(&self.user.to_account_info())
            .authority(Some(&self.update_authority.to_account_info()))
            .system_program(Some(&self.system_program.to_account_info()))
            .invoke_signed(&[signer_seeds])?;

        // Collection stats: total_staked -= 1
        self.update_total_staked(-1, signer_seeds)?;

        self.mint_rewards(amount)
    }
}
