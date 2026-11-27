# turbin3-week5-nft-staking-core

Non-custodial staking for Metaplex Core NFTs, written in Anchor for Week 5 of the Turbin3 Builders Cohort.

An NFT stays in its owner's wallet while it is staked. The program freezes it with the **FreezeDelegate** plugin and keeps the staking state on the asset itself with the **Attributes** plugin. Rewards are an SPL token minted by the program. On top of the class example this repo adds:

1. **`claim_rewards`**: collect the rewards earned so far without unstaking. The NFT stays staked and frozen.
2. **`burn_staked_nft`**: burn a staked NFT through the **BurnDelegate** plugin for a one-time bonus plus its unclaimed rewards.
3. **Collection stats**: a `total_staked` attribute on the **Collection** account, kept up to date on stake, unstake and burn.

Program id: `E2nH6MZDjnY2vGT9j81nDMkUHehQdhfxfgLhxXiVupCR`

Starting point: the class example [AndreiaCanadas/nft-staking-core](https://github.com/AndreiaCanadas/nft-staking-core) (`create_collection`, `mint_nft`, `initialize_config`, `stake`, `unstake`; Anchor 0.32.1, `mpl-core` 0.11.1). I kept its accounts, PDAs and attribute names and added the three tasks above. I skipped the optional Oracle plugin task. The TypeScript tests of the example are replaced by Rust tests on LiteSVM.

## Accounts

```
             collection (Metaplex Core)                    asset (Metaplex Core)
             ├─ update authority: PDA                      ├─ owner: user (never changes while staked)
             └─ Attributes: total_staked                   ├─ update authority: the collection
                       │                                   ├─ Attributes: staked, staked_at, claimed_at
                       │                                   ├─ FreezeDelegate { frozen }   authority: update authority
update_authority PDA ["update_authority", collection]      └─ BurnDelegate                authority: update authority
config PDA           ["config", collection]          ── mint authority of ──▶  rewards mint PDA ["rewards", config]
```

| Account | Seeds | Purpose |
|---|---|---|
| `update_authority` | `["update_authority", collection]` | Update authority of the collection, so the program is the only one that can change its plugins and the plugins of its assets |
| `config` | `["config", collection]` | Staking settings for one collection; mint authority of the rewards mint |
| `rewards_mint` | `["rewards", config]` | Reward token, 6 decimals |
| `user_rewards_ata` | ATA of (user, rewards mint) | Where rewards are minted; created if missing |

### Config

| Field | Meaning |
|---|---|
| `points_per_stake` | Reward tokens (base units) per staked NFT per full day |
| `freeze_period` | Days an NFT must stay staked before it can be unstaked or burned |
| `burn_bonus` | One-time reward for burning a staked NFT (new) |
| `rewards_bump`, `config_bump` | PDA bumps |

### Attributes

| Where | Key | Value |
|---|---|---|
| Asset | `staked` | `"true"` while staked, `"false"` after unstake |
| Asset | `staked_at` | Unix time of the stake. The freeze period counts from here. `"0"` after unstake |
| Asset | `claimed_at` | Unix time rewards are paid from (new). Set to the stake time, moved forward by each claim. `"0"` after unstake |
| Collection | `total_staked` | Number of NFTs of the collection currently staked (new) |

## Instructions

| Instruction | Signer | Args | What it does |
|---|---|---|---|
| `create_collection` | payer, collection | `name, uri` | Creates the Core collection with the PDA as update authority and an Attributes plugin holding `total_staked = 0` |
| `mint_nft` | user, asset | `name, uri` | Mints a Core asset into the collection |
| `initialize_config` | admin | `points_per_stake, freeze_period, burn_bonus` | Creates the config and the rewards mint |
| `stake` | owner | – | Writes `staked`, `staked_at`, `claimed_at`, freezes the asset, adds the BurnDelegate, `total_staked += 1` |
| `claim_rewards` | owner | – | Mints `full days since claimed_at × points_per_stake`, moves `claimed_at` forward by those days. The NFT stays staked and frozen |
| `unstake` | owner | – | After the freeze period: mints the unclaimed rewards, resets the attributes, thaws, removes the BurnDelegate, `total_staked -= 1` |
| `burn_staked_nft` | owner | – | After the freeze period: thaws, burns the asset through the BurnDelegate, `total_staked -= 1`, mints `burn_bonus + unclaimed rewards` |

`unstake`, `claim_rewards` and `burn_staked_nft` take the same accounts (`StakedNft` in [`instructions/staked_nft.rs`](programs/nft-staking-core/src/instructions/staked_nft.rs)).

## How the three tasks work

### 1. Claim rewards without unstaking

```
rewards    = floor((now - claimed_at) / 86_400) × points_per_stake
claimed_at = claimed_at + days_paid × 86_400
```

- The NFT is never thawed. `claim_rewards` only rewrites the Attributes plugin (the update authority can do that while the asset is frozen) and mints to the user's ATA.
- **No double claims.** Each paid day moves `claimed_at` forward, so the same day can't be paid twice, and a claim with less than a full day accrued fails with `NothingToClaim`.
- **No lost time.** `claimed_at` moves by whole days, not to `now`. If you claim after 2 days and 20 hours, the 20 hours count towards the next day.
- **The freeze period isn't reset.** It is a separate attribute: `staked_at` stays at the stake time, so claiming doesn't push back when the NFT can be unstaked. `unstake` then pays only the days since the last claim.

### 2. Burn-to-earn with BurnDelegate

- **At stake time** the owner adds a `BurnDelegate` plugin with `UpdateAuthority` as its authority. That resolves to the collection's update authority, the program PDA. BurnDelegate is an owner-managed plugin, so adding it needs the owner's signature, which `stake` already has.
- **At burn time** the program signs `BurnV1` as the PDA, and the BurnDelegate approves it.
- **Thaw first.** A frozen `FreezeDelegate` rejects a burn even when the BurnDelegate approves it (`freeze_delegate.rs:48:Reject` in the Core logs), so `burn_staked_nft` thaws the asset in the same instruction before burning it. I checked this by removing the thaw: the burn tests then fail with that rejection.
- **Burn rules.** Burning needs a staked NFT past its freeze period, the same rule as `unstake`. Without it, anyone could mint an NFT, stake it and burn it right away for the bonus.
- **Payout.** The user gets `burn_bonus` plus the unclaimed rewards. The collection's `current_size` and `total_staked` both go down by one.
- **Removed on unstake.** `unstake` removes the BurnDelegate again, so the program only holds burn rights over NFTs that are staked.
- **No bypass.** While the NFT is staked, the owner can't burn or transfer it by calling Core directly, because the freeze rejects both.

### 3. `total_staked` on the collection

- `create_collection` adds an Attributes plugin to the collection with `total_staked = "0"`. Its authority is the update authority PDA.
- `stake` adds 1. `unstake` and `burn_staked_nft` subtract 1, through `UpdateCollectionPluginV1` signed by the PDA (`update_total_staked` in [`staking.rs`](programs/nft-staking-core/src/staking.rs)).
- A collection that doesn't have the plugin yet gets it on its first stake, starting from 0.
- Other attributes on the collection are kept. The counter uses checked maths, so it can't wrap below 0.

## Errors

| Error | When |
|---|---|
| `InvalidOwner` | The signer doesn't own the NFT (`stake`, `claim_rewards`, `unstake`, `burn_staked_nft`) |
| `InvalidAuthority` | The NFT or collection doesn't belong to this program's update authority PDA |
| `AlreadyStaked` | `stake` on a staked NFT |
| `NotStaked` | `claim_rewards`, `unstake` or `burn_staked_nft` on an NFT that isn't staked |
| `FreezePeriodNotElapsed` | `unstake` or `burn_staked_nft` before `freeze_period` full days (at least 1) |
| `NothingToClaim` | `claim_rewards` with less than one full day since `claimed_at` |
| `InvalidTimestamp`, `InvalidCollectionStats`, `Overflow` | Corrupt attribute values or arithmetic overflow |

## Build and test

Requirements: Rust (the toolchain in `rust-toolchain.toml`, 1.89.0), the Solana CLI (I used Agave 4.3.1) and optionally the Anchor CLI. Tested with LiteSVM 0.7.1.

```bash
git clone https://github.com/viraj-mahida/turbin3-week5-nft-staking-core.git
cd turbin3-week5-nft-staking-core

# build the program to target/deploy/nft_staking_core.so
cargo build-sbf --arch v0

# run the LiteSVM tests (they load the .so from target/deploy)
cargo test
```

`anchor test --skip-build` runs the same two steps through the script in `Anchor.toml`.

> **Why `--arch v0`?** Agave 4.x defaults `cargo build-sbf` to a newer SBPF version that LiteSVM 0.7 (the release that matches Anchor 0.32's Solana 2.x crates) can't load. A v0 build loads everywhere.

**Metaplex Core program.** The tests load the real program from [`tests/fixtures/mpl_core.so`](programs/nft-staking-core/tests/fixtures/mpl_core.so).

- It was dumped from mainnet with `solana program dump -u m CoREENxT6tW1HoK8ypY1SxRMZTcVPm7R94rH4PZNhX7d mpl_core.so`. That was the build last deployed in slot 455005931.
- SHA-256: `51d41542456639a01820c747e72b9d3b4ca258930a5bbb7e78db0cda133dc209`.

**Test setup.** Each test starts a fresh LiteSVM with:

- this program and Metaplex Core
- a collection with `points_per_stake = 100`, `freeze_period = 2` days and `burn_bonus = 10_000`
- the clock set to 2026-01-01 00:00 UTC

Day-based rewards are tested by moving the `Clock` sysvar forward (`TestEnv::warp`). The test setup is in [`tests/common/mod.rs`](programs/nft-staking-core/tests/common/mod.rs). It reads the asset and collection with `mpl_core::{Asset, Collection}::deserialize`, so the tests check the real plugin data, not only that a transaction succeeded.

| File | Tests |
|---|---|
| `stake_unstake.rs` | `stake_freezes_the_nft_and_adds_a_burn_delegate`, `stake_rejects_a_wrong_owner_and_a_double_stake`, `unstake_before_the_freeze_period_fails`, `unstake_by_a_wrong_owner_or_when_not_staked_fails`, `unstake_pays_rewards_thaws_and_revokes_the_burn_delegate` |
| `claim_rewards.rs` | `claim_pays_full_days_and_the_nft_stays_staked_and_frozen`, `rewards_cannot_be_claimed_twice`, `claim_before_a_full_day_fails`, `claim_when_not_staked_fails`, `claim_by_a_wrong_owner_fails`, `unstake_after_a_claim_pays_only_the_unclaimed_days`, `claim_does_not_reset_the_freeze_period` |
| `burn_staked_nft.rs` | `burn_pays_bonus_plus_accrued_rewards_and_destroys_the_asset`, `burn_after_a_claim_pays_the_bonus_plus_only_unclaimed_days`, `burn_when_not_staked_fails`, `burn_before_the_freeze_period_fails`, `burn_by_a_wrong_owner_fails`, `a_staked_nft_cannot_be_burned_or_transferred_outside_the_program` |
| `collection_stats.rs` | `a_new_collection_starts_with_total_staked_zero`, `total_staked_follows_stake_unstake_and_burn`, `failed_operations_leave_total_staked_unchanged` |

21 integration tests, plus Anchor's generated `test_id` unit test.

![All tests passing](assets/tests-passing.png)

## What I learned

- **Plugin order matters.** BurnDelegate approves the burn, but a frozen FreezeDelegate rejects it, and a reject wins. So the burn has to thaw first, inside the same instruction, so the NFT is never left thawed and unstaked.
- **Owner-managed vs authority-managed plugins.** FreezeDelegate and BurnDelegate are owner-managed: only the owner can add them, and that's why `stake` has the owner sign those CPIs. Attributes is authority-managed, so the update authority PDA can rewrite it at any time, even while the asset is frozen.
- **`UpdateAuthority` as a plugin authority follows the collection.** The asset's update authority is the collection, so a plugin with authority `UpdateAuthority` can be used by the collection's update authority, the program PDA.
- **Two timestamps are better than one.** Resetting `staked_at` on claim would also restart the freeze period. Keeping `claimed_at` separate means rewards and the lock period don't interfere.
- **Clock warping makes day-based logic testable.** LiteSVM lets the tests set `unix_timestamp` directly, so "3 days and 5 hours later" is one line.

## Known limitations

This is an assignment, not a production staking program:

- `mint_nft` is open to anyone, as in the class example, so the burn bonus is only limited by the freeze period. A real collection would gate minting.
- Rewards are raw base units of a 6-decimal token (`100` per day is 0.0001 tokens), as in the class example.
- `initialize_config` can be called by anyone for a collection made by this program, once. There is no admin field or way to change the settings later.
- The program keypair isn't in the repo. Deploying means generating a new one and updating `declare_id!` and `Anchor.toml`.
