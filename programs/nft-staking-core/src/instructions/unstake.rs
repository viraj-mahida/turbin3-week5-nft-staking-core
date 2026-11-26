use crate::instructions::staked_nft::*;
use crate::staking::{
    full_days, require_freeze_period, rewards_for, staked_info, with_attribute, CLAIMED_AT, STAKED,
    STAKED_AT,
};
use anchor_lang::prelude::*;
use mpl_core::{
    accounts::BaseAssetV1,
    fetch_plugin,
    instructions::RemovePluginV1CpiBuilder,
    types::{BurnDelegate, PluginType},
};

impl<'info> StakedNft<'info> {
    pub fn unstake(&mut self, bumps: &StakedNftBumps) -> Result<()> {
        self.verify()?;

        let collection_key = self.collection.key();
        let signer_seeds: &[&[u8]] = &[
            b"update_authority",
            collection_key.as_ref(),
            &[bumps.update_authority],
        ];

        // The NFT must be staked and past its freeze period
        let now = Clock::get()?.unix_timestamp;
        let info = staked_info(&self.nft.to_account_info())?;
        require_freeze_period(info.staked_at, now, self.config.freeze_period)?;

        // Rewards for the full days since the last claim (or the stake)
        let amount = rewards_for(
            full_days(info.claimed_at, now)?,
            self.config.points_per_stake,
        )?;

        // Reset the staking attributes
        let attribute_list = with_attribute(info.attributes, STAKED, "false".to_string());
        let attribute_list = with_attribute(attribute_list, STAKED_AT, "0".to_string());
        let attribute_list = with_attribute(attribute_list, CLAIMED_AT, "0".to_string());
        self.write_attributes(attribute_list, signer_seeds)?;

        // Unfreeze the NFT (Thaw the asset)
        self.set_frozen(false, signer_seeds)?;

        // Revoke the burn delegation given at stake time (owner-managed, so
        // the owner signs)
        if fetch_plugin::<BaseAssetV1, BurnDelegate>(
            &self.nft.to_account_info(),
            PluginType::BurnDelegate,
        )
        .is_ok()
        {
            RemovePluginV1CpiBuilder::new(&self.mpl_core_program.to_account_info())
                .asset(&self.nft.to_account_info())
                .collection(Some(&self.collection.to_account_info()))
                .payer(&self.user.to_account_info())
                .authority(Some(&self.user.to_account_info()))
                .system_program(&self.system_program.to_account_info())
                .plugin_type(PluginType::BurnDelegate)
                .invoke()?;
        }

        // Collection stats: total_staked -= 1
        self.update_total_staked(-1, signer_seeds)?;

        // Mint rewards tokens to user's ATA
        self.mint_rewards(amount)
    }
}
