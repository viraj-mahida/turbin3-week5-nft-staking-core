//! Test setup: LiteSVM with this program and the Metaplex Core program
//! (`tests/fixtures/mpl_core.so`, dumped from mainnet).

#![allow(dead_code, clippy::result_large_err)]

use anchor_lang::{AccountDeserialize, InstructionData, ToAccountMetas};
use anchor_spl::{
    associated_token::{self, get_associated_token_address},
    token::{self, spl_token},
};
use litesvm::{types::FailedTransactionMetadata, LiteSVM};
use mpl_core::{types::Attribute, Asset, Collection};
use nft_staking_core::{errors::StakingError, staking::SECONDS_PER_DAY, state::Config};
use solana_sdk::{
    clock::Clock,
    instruction::{Instruction, InstructionError},
    program_pack::Pack,
    pubkey::Pubkey,
    signature::Keypair,
    signer::Signer,
    transaction::{Transaction, TransactionError},
};

/// System program id.
const SYSTEM_PROGRAM_ID: Pubkey = anchor_lang::system_program::ID;

pub const POINTS_PER_STAKE: u32 = 100;
pub const FREEZE_PERIOD_DAYS: u8 = 2;
pub const BURN_BONUS: u64 = 10_000;

/// Start of the test chain clock (2026-01-01 00:00:00 UTC).
pub const START: i64 = 1_767_225_600;

pub type TxResult = Result<(), FailedTransactionMetadata>;

pub struct TestEnv {
    pub svm: LiteSVM,
    pub admin: Keypair,
    pub collection: Pubkey,
    pub update_authority: Pubkey,
    pub config: Pubkey,
    pub rewards_mint: Pubkey,
}

impl TestEnv {
    /// Program + Metaplex Core, a collection and its staking config.
    pub fn new() -> Self {
        let mut svm = LiteSVM::new();
        let root = env!("CARGO_MANIFEST_DIR");
        svm.add_program_from_file(
            nft_staking_core::ID,
            format!("{root}/../../target/deploy/nft_staking_core.so"),
        )
        .expect("run `anchor build` (or `cargo build-sbf`) first");
        svm.add_program_from_file(mpl_core::ID, format!("{root}/tests/fixtures/mpl_core.so"))
            .unwrap();

        let mut clock = svm.get_sysvar::<Clock>();
        clock.unix_timestamp = START;
        svm.set_sysvar(&clock);

        let admin = Keypair::new();
        svm.airdrop(&admin.pubkey(), 100_000_000_000).unwrap();

        let collection = Keypair::new();
        let (update_authority, _) = Pubkey::find_program_address(
            &[b"update_authority", collection.pubkey().as_ref()],
            &nft_staking_core::ID,
        );
        let (config, _) = Pubkey::find_program_address(
            &[b"config", collection.pubkey().as_ref()],
            &nft_staking_core::ID,
        );
        let (rewards_mint, _) =
            Pubkey::find_program_address(&[b"rewards", config.as_ref()], &nft_staking_core::ID);

        let mut h = Self {
            svm,
            admin,
            collection: collection.pubkey(),
            update_authority,
            config,
            rewards_mint,
        };

        let ix = h.ix(
            nft_staking_core::accounts::CreateCollection {
                payer: h.admin.pubkey(),
                collection: collection.pubkey(),
                update_authority,
                system_program: SYSTEM_PROGRAM_ID,
                mpl_core_program: mpl_core::ID,
            },
            nft_staking_core::instruction::CreateCollection {
                name: "Staking Collection".into(),
                uri: "https://example.com/collection.json".into(),
            },
        );
        let admin = h.admin.insecure_clone();
        h.send(&[ix], &[&admin, &collection]).unwrap();

        let ix = h.ix(
            nft_staking_core::accounts::InitConfig {
                admin: h.admin.pubkey(),
                collection: h.collection,
                update_authority,
                config,
                rewards_mint,
                system_program: SYSTEM_PROGRAM_ID,
                token_program: token::ID,
            },
            nft_staking_core::instruction::InitializeConfig {
                points_per_stake: POINTS_PER_STAKE,
                freeze_period: FREEZE_PERIOD_DAYS,
                burn_bonus: BURN_BONUS,
            },
        );
        h.send(&[ix], &[&admin]).unwrap();
        h
    }

    pub fn ix(&self, accounts: impl ToAccountMetas, data: impl InstructionData) -> Instruction {
        Instruction {
            program_id: nft_staking_core::ID,
            accounts: accounts.to_account_metas(None),
            data: data.data(),
        }
    }

    pub fn send(&mut self, ixs: &[Instruction], signers: &[&Keypair]) -> TxResult {
        let tx = Transaction::new_signed_with_payer(
            ixs,
            Some(&signers[0].pubkey()),
            signers,
            self.svm.latest_blockhash(),
        );
        let result = self.svm.send_transaction(tx).map(|_| ());
        // A fresh blockhash so an identical transaction can be sent again.
        self.svm.expire_blockhash();
        result
    }

    pub fn user(&mut self) -> Keypair {
        let user = Keypair::new();
        self.svm.airdrop(&user.pubkey(), 10_000_000_000).unwrap();
        user
    }

    pub fn mint_nft(&mut self, owner: &Keypair) -> Pubkey {
        let nft = Keypair::new();
        let ix = self.ix(
            nft_staking_core::accounts::Mint {
                user: owner.pubkey(),
                nft: nft.pubkey(),
                collection: self.collection,
                update_authority: self.update_authority,
                system_program: SYSTEM_PROGRAM_ID,
                mpl_core_program: mpl_core::ID,
            },
            nft_staking_core::instruction::MintNft {
                name: "Staker".into(),
                uri: "https://example.com/nft.json".into(),
            },
        );
        self.send(&[ix], &[owner, &nft]).unwrap();
        nft.pubkey()
    }

    pub fn stake(&mut self, user: &Keypair, nft: &Pubkey) -> TxResult {
        let ix = self.ix(
            nft_staking_core::accounts::Stake {
                user: user.pubkey(),
                update_authority: self.update_authority,
                config: self.config,
                nft: *nft,
                collection: self.collection,
                mpl_core_program: mpl_core::ID,
                system_program: SYSTEM_PROGRAM_ID,
            },
            nft_staking_core::instruction::Stake {},
        );
        self.send(&[ix], &[user])
    }

    fn staked_nft_accounts(
        &self,
        user: &Keypair,
        nft: &Pubkey,
    ) -> nft_staking_core::accounts::StakedNft {
        nft_staking_core::accounts::StakedNft {
            user: user.pubkey(),
            update_authority: self.update_authority,
            config: self.config,
            rewards_mint: self.rewards_mint,
            user_rewards_ata: self.rewards_ata(&user.pubkey()),
            nft: *nft,
            collection: self.collection,
            mpl_core_program: mpl_core::ID,
            system_program: SYSTEM_PROGRAM_ID,
            token_program: token::ID,
            associated_token_program: associated_token::ID,
        }
    }

    pub fn unstake(&mut self, user: &Keypair, nft: &Pubkey) -> TxResult {
        let ix = self.ix(
            self.staked_nft_accounts(user, nft),
            nft_staking_core::instruction::Unstake {},
        );
        self.send(&[ix], &[user])
    }

    pub fn claim(&mut self, user: &Keypair, nft: &Pubkey) -> TxResult {
        let ix = self.ix(
            self.staked_nft_accounts(user, nft),
            nft_staking_core::instruction::ClaimRewards {},
        );
        self.send(&[ix], &[user])
    }

    pub fn burn(&mut self, user: &Keypair, nft: &Pubkey) -> TxResult {
        let ix = self.ix(
            self.staked_nft_accounts(user, nft),
            nft_staking_core::instruction::BurnStakedNft {},
        );
        self.send(&[ix], &[user])
    }

    /// Moves the chain clock forward.
    pub fn warp(&mut self, seconds: i64) {
        let mut clock = self.svm.get_sysvar::<Clock>();
        clock.unix_timestamp += seconds;
        clock.slot += 1;
        self.svm.set_sysvar(&clock);
    }

    pub fn warp_days(&mut self, days: i64) {
        self.warp(days * SECONDS_PER_DAY);
    }

    pub fn now(&self) -> i64 {
        self.svm.get_sysvar::<Clock>().unix_timestamp
    }

    pub fn rewards_ata(&self, owner: &Pubkey) -> Pubkey {
        get_associated_token_address(owner, &self.rewards_mint)
    }

    /// Reward token balance of `owner` (0 if the ATA doesn't exist yet).
    pub fn rewards_balance(&self, owner: &Pubkey) -> u64 {
        self.svm
            .get_account(&self.rewards_ata(owner))
            .map(|a| spl_token::state::Account::unpack(&a.data).unwrap().amount)
            .unwrap_or(0)
    }

    pub fn rewards_supply(&self) -> u64 {
        let account = self.svm.get_account(&self.rewards_mint).unwrap();
        spl_token::state::Mint::unpack(&account.data)
            .unwrap()
            .supply
    }

    pub fn config_account(&self) -> Config {
        let account = self.svm.get_account(&self.config).unwrap();
        Config::try_deserialize(&mut account.data.as_slice()).unwrap()
    }

    pub fn asset(&self, nft: &Pubkey) -> Box<Asset> {
        let account = self.svm.get_account(nft).unwrap();
        Asset::deserialize(&account.data).unwrap()
    }

    pub fn collection_account(&self) -> Box<Collection> {
        let account = self.svm.get_account(&self.collection).unwrap();
        Collection::deserialize(&account.data).unwrap()
    }

    /// `total_staked` attribute on the collection.
    pub fn total_staked(&self) -> u64 {
        let collection = self.collection_account();
        let attributes = collection
            .plugin_list
            .attributes
            .expect("collection attributes");
        find(&attributes.attributes.attribute_list, "total_staked")
            .expect("total_staked attribute")
            .parse()
            .unwrap()
    }

    /// Value of an attribute on the asset.
    pub fn attribute(&self, nft: &Pubkey, key: &str) -> Option<String> {
        let asset = self.asset(nft);
        let attributes = asset.plugin_list.attributes?;
        find(&attributes.attributes.attribute_list, key)
    }

    pub fn is_frozen(&self, nft: &Pubkey) -> bool {
        self.asset(nft)
            .plugin_list
            .freeze_delegate
            .map(|p| p.freeze_delegate.frozen)
            .unwrap_or(false)
    }

    pub fn has_burn_delegate(&self, nft: &Pubkey) -> bool {
        self.asset(nft).plugin_list.burn_delegate.is_some()
    }
}

fn find(attributes: &[Attribute], key: &str) -> Option<String> {
    attributes
        .iter()
        .find(|a| a.key == key)
        .map(|a| a.value.clone())
}

/// Asserts the transaction failed with this program's `expected` error.
#[track_caller]
pub fn assert_staking_error(result: TxResult, expected: StakingError) {
    let err = result.expect_err("expected the transaction to fail");
    let code = anchor_lang::error::ERROR_CODE_OFFSET + expected as u32;
    assert!(
        matches!(err.err, TransactionError::InstructionError(_, InstructionError::Custom(c)) if c == code),
        "expected {expected:?} ({code}), got {:?}\n{}",
        err.err,
        err.meta.logs.join("\n")
    );
}

/// Asserts the transaction failed (any error), returning its logs.
#[track_caller]
pub fn assert_fails(result: TxResult) -> Vec<String> {
    result
        .expect_err("expected the transaction to fail")
        .meta
        .logs
}
