use anchor_lang::prelude::*;

#[account]
#[derive(InitSpace)]
pub struct Config {
    pub points_per_stake: u32, // Reward tokens earned per staked NFT per full day
    pub freeze_period: u8,     // Minimum days an NFT must stay staked before unstake or burn
    pub burn_bonus: u64,       // One-time reward for burning a staked NFT
    pub rewards_bump: u8,      // Bump seed for the rewards mint PDA
    pub config_bump: u8,       // Bump seed for the config account PDA
}
