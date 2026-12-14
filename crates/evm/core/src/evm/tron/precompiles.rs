//! java-tron precompiled contracts for tron-revm (TVM Osaka / GreatVoyage-v4.8.2.4).
//!
//! Tron's precompile set (`actuator/.../vm/PrecompiledContracts.java` @GreatVoyage-v4.8.2.4,
//! audited 2026-12-14 against live mainnet `getAllowTvmOsaka = 1`) diverges from Ethereum's
//! in several ways that silently corrupt results if left on the vanilla revm set:
//!
//! - **`0x01` ECRecover** returns the Tron 21-byte address form. java-tron wraps
//!   `SignUtils.signatureToAddress` (which is `Hash.sha3omit12` = `0x41 || keccak256(pub)[12..32]`,
//!   a 21-byte value) in `new DataWord(..)`, which left-pads it into the word. So the output word
//!   is `[0u8;11] ++ 0x41 ++ eth20`, i.e. Ethereum's word with byte 11 set to `0x41`. (Verified
//!   from `Hash.sha3omit12`, `DecodeUtil.addressPreFixByte` = mainnet `0x41`, and the
//!   `DataWord(byte[])` left-pad constructor.)
//! - **`0x03`** is NOT ripemd160: java-tron computes `sha256(sha256(data)[0..20])`
//!   (`PrecompiledContracts.Ripempd160.execute`). The real ripemd160 lives at `0x020003`.
//! - **`0x05` ModExp** uses TVM Osaka semantics (TIP-7823 1024-byte length cap, TIP-7883
//!   repricing with 500 minimum energy, and TIP-871 zero-modulus returning `mod_len` zero bytes),
//!   matching `revm::precompile::modexp::osaka_run`.
//! - **`0x09`/`0x0a`** are BatchValidateSign (TIP-43) and ValidateMultiSign (TIP-60), which collide
//!   with Ethereum's blake2f (`0x09`) and KZG point-eval (`0x0a`). Under TVM Osaka (TIP-854), both
//!   enforce `isValidAbiEncoding` (word-aligned, `tail > 0`, `tail % (item_words * 32) == 0`) and
//!   halt on invalid ABI framing.
//! - **`0x100` P256Verify** (TIP-7951, secp256r1 verification at 6900 energy) is active under TVM
//!   Osaka and matches `revm::precompile::secp256r1::P256VERIFY_OSAKA`.
//!
//! The map is a **clamp**, not an extension of revm's set: [`tron_precompiles_map`]
//! returns a zero-allocation `PrecompilesMap::from_static` backed by a `OnceLock<Precompiles>`
//! initialized with only the java-tron set. This makes "no BLS12-381 (`0x0b`-`0x11`)" true
//! *by construction* at any config `evm_version`: those Ethereum-only precompiles do not exist
//! on TRON, so a call to one is an ordinary empty-account call (success, empty output).

use std::{borrow::Cow, sync::OnceLock};

use alloy_evm::precompiles::PrecompilesMap;
use alloy_primitives::{Address, Bytes};
use foundry_evm_networks::tron::{
    AVAILABLE_UNFREEZE_V2_SIZE, BATCH_VALIDATE_SIGN, BLAKE2F, BN128_ADD, BN128_MUL, BN128_PAIRING,
    CHECK_UN_DELEGATE_RESOURCE, DELEGATABLE_RESOURCE, ECRECOVER, ETH_RIPEMD160,
    EXPIRE_UNFREEZE_BALANCE_V2, GET_CHAIN_PARAMETER, IDENTITY, IS_SR_CANDIDATE, MERKLE_HASH,
    MODEXP, P256_VERIFY, RECEIVED_VOTE_COUNT, RESOURCE_USAGE, RESOURCE_V2, REWARD_BALANCE,
    RIPEMD160_BROKEN, SHA256, TOTAL_ACQUIRED_RESOURCE, TOTAL_DELEGATED_RESOURCE, TOTAL_RESOURCE,
    TOTAL_VOTE_COUNT, UNFREEZABLE_BALANCE_V2, USED_VOTE_COUNT, VALIDATE_MULTISIGN,
    VERIFY_BURN_PROOF, VERIFY_MINT_PROOF, VERIFY_TRANSFER_PROOF, VOTE_COUNT,
};
use revm::precompile::{
    EthPrecompileOutput, EthPrecompileResult, Precompile, PrecompileHalt, PrecompileId,
    PrecompileOutput, PrecompileResult, Precompiles, bn254, calc_linear_cost, crypto, hash,
    identity, modexp, secp256k1, secp256r1,
};

/// Number of energy units charged per verified signature in BatchValidateSign
/// (`0x09`) and ValidateMultiSign (`0x0a`) — `ENGERYPERSIGN` in java-tron.
const ENERGY_PER_SIGN: u64 = 1500;

/// Maximum signatures accepted by BatchValidateSign under
/// `allowTvmSelfdestructRestriction` (`MAX_SIZE` = 16).
const BATCH_MAX_SIZE: usize = 16;

/// Length of a Tron signature (`VMConstant.SIG_LENGTH`), r ‖ s ‖ v.
const SIG_LENGTH: usize = 65;

/// Generates a zero-allocation `Precompile` entry for a fixed-energy loud-fail
/// stub (shielded-TRC20 / vote / FreezeV2 precompiles that require chain/zk state).
macro_rules! tron_stub {
    ($fn_name:ident, $addr:expr, $label:expr, $energy:expr) => {{
        fn $fn_name(_input: &[u8], gas_limit: u64, reservoir: u64) -> PrecompileResult {
            stub_precompile(gas_limit, reservoir, $label, $energy)
        }
        Precompile::new(custom($label), $addr, $fn_name)
    }};
}

/// Returns the full java-tron precompile set as static [`Precompile`] entries.
///
/// Installed once into a `OnceLock<Precompiles>` by [`tron_precompiles_static`]
/// so every `create_evm` call borrows the table via [`PrecompilesMap::from_static`]
/// with zero heap allocations.
pub fn tron_precompiles() -> Vec<Precompile> {
    vec![
        // Standard 0x01-0x08. Faithful cores reused from revm-precompile.
        eth_entry(PrecompileId::EcRec, ECRECOVER, |i, g, r| wrap_eth(tron_ecrecover_run, i, g, r)),
        eth_entry(PrecompileId::Sha256, SHA256, |i, g, r| wrap_eth(hash::sha256_run, i, g, r)),
        eth_entry(custom("tron ripemd(sha256d)"), RIPEMD160_BROKEN, |i, g, r| {
            wrap_eth(tron_double_sha256_run, i, g, r)
        }),
        eth_entry(PrecompileId::Identity, IDENTITY, |i, g, r| {
            wrap_eth(identity::identity_run, i, g, r)
        }),
        eth_entry(PrecompileId::ModExp, MODEXP, |i, g, r| wrap_eth(tron_modexp_run, i, g, r)),
        eth_entry(PrecompileId::Bn254Add, BN128_ADD, |i, g, r| wrap_eth(bn128_add_run, i, g, r)),
        eth_entry(PrecompileId::Bn254Mul, BN128_MUL, |i, g, r| wrap_eth(bn128_mul_run, i, g, r)),
        eth_entry(PrecompileId::Bn254Pairing, BN128_PAIRING, |i, g, r| {
            wrap_eth(bn128_pairing_run, i, g, r)
        }),
        // TIP-43 / TIP-60. Override blake2f / KZG at 0x09 / 0x0a.
        eth_entry(custom("tron batchvalidatesign"), BATCH_VALIDATE_SIGN, |i, g, r| {
            wrap_eth(tron_batch_validate_sign_run, i, g, r)
        }),
        eth_entry(custom("tron validatemultisign"), VALIDATE_MULTISIGN, |i, g, r| {
            wrap_eth(tron_validate_multisign_run, i, g, r)
        }),
        // TIP-7951 (TVM Osaka): secp256r1 signature verification at 0x100 (6900 energy).
        eth_entry(PrecompileId::P256Verify, P256_VERIFY, |i, g, r| {
            wrap_eth(secp256r1::p256_verify_osaka, i, g, r)
        }),
        // allowTvmCompatibleEvm set: the real ripemd160 and blake2f.
        eth_entry(PrecompileId::Ripemd160, ETH_RIPEMD160, |i, g, r| {
            wrap_eth(hash::ripemd160_run, i, g, r)
        }),
        eth_entry(PrecompileId::Blake2F, BLAKE2F, |i, g, r| {
            wrap_eth(revm::precompile::blake2::run, i, g, r)
        }),
        // Shielded-TRC20 / vote / FreezeV2 precompiles: loud-fail stubs that charge
        // the exact java-tron `getEnergyForData` cost then revert cleanly.
        tron_stub!(stub_verify_mint_proof, VERIFY_MINT_PROOF, "VerifyMintProof", 150_000),
        tron_stub!(stub_verify_transfer_proof, VERIFY_TRANSFER_PROOF, "VerifyTransferProof", 200_000),
        tron_stub!(stub_verify_burn_proof, VERIFY_BURN_PROOF, "VerifyBurnProof", 150_000),
        tron_stub!(stub_merkle_hash, MERKLE_HASH, "MerkleHash", 500),
        tron_stub!(stub_reward_balance, REWARD_BALANCE, "RewardBalance", 500),
        tron_stub!(stub_is_sr_candidate, IS_SR_CANDIDATE, "IsSrCandidate", 20),
        tron_stub!(stub_vote_count, VOTE_COUNT, "VoteCount", 500),
        tron_stub!(stub_used_vote_count, USED_VOTE_COUNT, "UsedVoteCount", 20),
        tron_stub!(stub_received_vote_count, RECEIVED_VOTE_COUNT, "ReceivedVoteCount", 20),
        tron_stub!(stub_total_vote_count, TOTAL_VOTE_COUNT, "TotalVoteCount", 20),
        tron_stub!(stub_get_chain_parameter, GET_CHAIN_PARAMETER, "GetChainParameter", 50),
        tron_stub!(stub_available_unfreeze_v2_size, AVAILABLE_UNFREEZE_V2_SIZE, "AvailableUnfreezeV2Size", 50),
        tron_stub!(stub_unfreezable_balance_v2, UNFREEZABLE_BALANCE_V2, "UnfreezableBalanceV2", 50),
        tron_stub!(stub_expire_unfreeze_balance_v2, EXPIRE_UNFREEZE_BALANCE_V2, "ExpireUnfreezeBalanceV2", 50),
        tron_stub!(stub_delegatable_resource, DELEGATABLE_RESOURCE, "DelegatableResource", 50),
        tron_stub!(stub_resource_v2, RESOURCE_V2, "ResourceV2", 50),
        tron_stub!(stub_check_un_delegate_resource, CHECK_UN_DELEGATE_RESOURCE, "CheckUnDelegateResource", 50),
        tron_stub!(stub_resource_usage, RESOURCE_USAGE, "ResourceUsage", 50),
        tron_stub!(stub_total_resource, TOTAL_RESOURCE, "TotalResource", 50),
        tron_stub!(stub_total_delegated_resource, TOTAL_DELEGATED_RESOURCE, "TotalDelegatedResource", 50),
        tron_stub!(stub_total_acquired_resource, TOTAL_ACQUIRED_RESOURCE, "TotalAcquiredResource", 50),
    ]
}

/// Lazily initialized static [`Precompiles`] table containing only the 34
/// java-tron precompiles (cached once per process).
pub fn tron_precompiles_static() -> &'static Precompiles {
    static TRON_PRECOMPILES_STATIC: OnceLock<Precompiles> = OnceLock::new();
    TRON_PRECOMPILES_STATIC.get_or_init(|| {
        let mut precompiles = Precompiles::default();
        precompiles.extend(tron_precompiles());
        precompiles
    })
}

/// Builds the java-tron precompile map as a zero-allocation **clamp**: it borrows
/// [`tron_precompiles_static`] directly via [`PrecompilesMap::from_static`], so
/// the result is always exactly the java-tron set and no Ethereum-only precompile
/// (BLS12-381 `0x0b`-`0x11`) can leak in for any config `evm_version`.
pub fn tron_precompiles_map() -> PrecompilesMap {
    PrecompilesMap::from_static(tron_precompiles_static())
}

/// A custom [`PrecompileId`] from a static label.
const fn custom(label: &'static str) -> PrecompileId {
    PrecompileId::Custom(Cow::Borrowed(label))
}

const fn eth_entry(
    id: PrecompileId,
    address: Address,
    f: revm::precompile::PrecompileFn,
) -> Precompile {
    Precompile::new(id, address, f)
}

#[inline]
fn wrap_eth(
    f: fn(&[u8], u64) -> EthPrecompileResult,
    input: &[u8],
    gas_limit: u64,
    reservoir: u64,
) -> PrecompileResult {
    Ok(PrecompileOutput::from_eth_result(f(input, gas_limit), reservoir))
}

/// Executes a loud-fail stub that charges `energy` then reverts with a message.
fn stub_precompile(
    gas_limit: u64,
    reservoir: u64,
    name: &'static str,
    energy: u64,
) -> PrecompileResult {
    if energy > gas_limit {
        return Ok(PrecompileOutput::halt(PrecompileHalt::OutOfGas, reservoir));
    }
    let msg = format!(
        "tron precompile {name} is a stub (needs chain/zk state; unavailable in local tests)"
    );
    Ok(PrecompileOutput::revert(energy, Bytes::from(msg.into_bytes()), reservoir))
}

/// `0x06` alt_bn128 addition with Istanbul pricing (150).
fn bn128_add_run(input: &[u8], gas_limit: u64) -> EthPrecompileResult {
    bn254::run_add(input, bn254::add::ISTANBUL_ADD_GAS_COST, gas_limit)
}

/// `0x07` alt_bn128 scalar multiplication with Istanbul pricing (6000).
fn bn128_mul_run(input: &[u8], gas_limit: u64) -> EthPrecompileResult {
    bn254::run_mul(input, bn254::mul::ISTANBUL_MUL_GAS_COST, gas_limit)
}

/// `0x08` alt_bn128 pairing with Istanbul pricing (34000·k + 45000).
fn bn128_pairing_run(input: &[u8], gas_limit: u64) -> EthPrecompileResult {
    bn254::run_pair(
        input,
        bn254::pair::ISTANBUL_PAIR_PER_POINT,
        bn254::pair::ISTANBUL_PAIR_BASE,
        gas_limit,
    )
}

/// `0x01` ECRecover in java-tron's 21-byte-address form.
///
/// Reuses revm's secp256k1 recover (identical curve, identical 3000 energy,
/// identical input parsing and validity rules), then rewrites the output word
/// from Ethereum's `[0u8;12] ++ eth20` to Tron's `[0u8;11] ++ 0x41 ++ eth20` by
/// setting byte 11 to the mainnet address prefix `0x41`. On recovery failure
/// java-tron returns an empty result, matching revm's empty output.
pub fn tron_ecrecover_run(input: &[u8], gas_limit: u64) -> EthPrecompileResult {
    let out = secp256k1::ec_recover_run(input, gas_limit)?;
    if out.bytes.len() == 32 {
        let mut word = out.bytes.to_vec();
        word[11] = 0x41;
        Ok(EthPrecompileOutput::new(out.gas_used, word.into()))
    } else {
        Ok(out)
    }
}

/// `0x03` java-tron's broken "ripemd160": `sha256(sha256(data)[0..20])`
/// (`PrecompiledContracts.Ripempd160.execute`). Energy 600 + 120/word.
pub fn tron_double_sha256_run(input: &[u8], gas_limit: u64) -> EthPrecompileResult {
    let cost = calc_linear_cost(input.len(), 600, 120);
    if cost > gas_limit {
        return Err(PrecompileHalt::OutOfGas);
    }
    let first = crypto().sha256(input);
    let out = crypto().sha256(&first[..20]);
    Ok(EthPrecompileOutput::new(cost, out.to_vec().into()))
}

/// `0x05` ModExp in java-tron TVM Osaka form:
/// - TIP-7823: rejects `baseLen`, `expLen`, or `modLen` > 1024 bytes.
/// - TIP-7883: repriced energy schedule with 500 minimum cost.
/// - TIP-871: zero modulus returns `modLen` zero bytes (matching Ethereum/Osaka).
///
/// Identical to `revm::precompile::modexp::osaka_run`.
pub fn tron_modexp_run(input: &[u8], gas_limit: u64) -> EthPrecompileResult {
    modexp::osaka_run(input, gas_limit)
}

/// TIP-854 (`PrecompiledContracts.isValidAbiEncoding`): verifies that `data` is
/// word-aligned (`len % 32 == 0`), has a non-empty tail after `header_words`,
/// and that the tail is an exact multiple of `item_words` words.
const fn is_valid_abi_encoding(data: &[u8], header_words: usize, item_words: usize) -> bool {
    if !data.len().is_multiple_of(32) {
        return false;
    }
    let Some(header_bytes) = header_words.checked_mul(32) else {
        return false;
    };
    let Some(item_bytes) = item_words.checked_mul(32) else {
        return false;
    };
    match data.len().checked_sub(header_bytes) {
        Some(tail) if tail > 0 => tail.is_multiple_of(item_bytes),
        _ => false,
    }
}

/// `0x09` BatchValidateSign (TIP-43 + TIP-854): `res[i] = 1` iff the `i`-th
/// recovered address matches `addresses[i]` (compared on the low 20 bytes),
/// else 0.
///
/// Energy is `((len/32 - 5) / 6) * 1500` (`getEnergyForData`). Under TVM Osaka
/// (TIP-854), calldata that fails `isValidAbiEncoding(data, 5, 6)` halts the
/// precompile call (equivalent to `Pair.of(false, EMPTY_BYTE_ARRAY)`).
pub fn tron_batch_validate_sign_run(input: &[u8], gas_limit: u64) -> EthPrecompileResult {
    let cost = per_sign_energy(input.len(), 6);
    if cost > gas_limit {
        return Err(PrecompileHalt::OutOfGas);
    }
    if !is_valid_abi_encoding(input, 5, 6) {
        return Err(PrecompileHalt::Other("invalid ABI encoding".into()));
    }
    Ok(EthPrecompileOutput::new(cost, batch_validate_sign_execute(input).to_vec().into()))
}

/// `0x0a` ValidateMultiSign (TIP-60 + TIP-854). Under TVM Osaka (TIP-854),
/// calldata that fails `isValidAbiEncoding(data, 5, 5)` halts the precompile
/// call. Otherwise, the local revm account model carries no Tron permission
/// structures, so this takes java-tron's `account == null` branch and returns
/// `DATA_FALSE` (32 zero bytes). Energy is `((len/32 - 5) / 5) * 1500`.
pub fn tron_validate_multisign_run(input: &[u8], gas_limit: u64) -> EthPrecompileResult {
    let cost = per_sign_energy(input.len(), 5);
    if cost > gas_limit {
        return Err(PrecompileHalt::OutOfGas);
    }
    if !is_valid_abi_encoding(input, 5, 5) {
        return Err(PrecompileHalt::Other("invalid ABI encoding".into()));
    }
    Ok(EthPrecompileOutput::new(cost, vec![0u8; 32].into()))
}

/// Energy shared by `0x09` (`items_per_sign` = 6) and `0x0a` (= 5):
/// `((len/WORD - 5) / items_per_sign) * 1500`. Java integer division truncates
/// toward zero, so any `len` under five words costs nothing.
fn per_sign_energy(len: usize, items_per_sign: u64) -> u64 {
    let words = (len / 32) as u64;
    words.checked_sub(5).map(|w| (w / items_per_sign) * ENERGY_PER_SIGN).unwrap_or(0)
}

/// Executes BatchValidateSign against `data`, returning the 32-byte flag word.
/// Faithfully replicates `PrecompiledContracts.BatchValidateSign.doExecute` with
/// `allowTvmSelfdestructRestriction` active: any index/parse failure yields the
/// all-zero word (the java outer `catch`).
fn batch_validate_sign_execute(data: &[u8]) -> [u8; 32] {
    batch_validate_sign_inner(data).unwrap_or([0u8; 32])
}

/// The fallible core of [`batch_validate_sign_execute`]; `None` (mapped to the
/// zero word) is java-tron's `Pair.of(true, new byte[32])` catch-all.
fn batch_validate_sign_inner(data: &[u8]) -> Option<[u8; 32]> {
    let hash = word_at(data, 0)?;
    // words[1] / words[2] are byte offsets to the signatures / addresses arrays.
    let sig_off = word_int_value_safe(&word_at(data, 1)?) / 32;
    let addr_off = word_int_value_safe(&word_at(data, 2)?) / 32;

    // allowTvmSelfdestructRestriction: both array lengths are capped at 16.
    let sig_len = word_int_value_safe(&word_at(data, sig_off)?);
    let addr_len = word_int_value_safe(&word_at(data, addr_off)?);
    if sig_len > BATCH_MAX_SIZE || addr_len > BATCH_MAX_SIZE {
        return Some([0u8; 32]);
    }

    // extractSigArray: each 65-byte signature lives at
    // (words[sig_off + i + 1]/32 + sig_off + 2) words into `data`.
    let mut signatures = Vec::with_capacity(sig_len);
    for i in 0..sig_len {
        let bytes_off = word_int_value_safe(&word_at(data, sig_off + i + 1)?) / 32;
        let start = bytes_off.checked_add(sig_off)?.checked_add(2)?.checked_mul(32)?;
        let end = start.checked_add(SIG_LENGTH)?;
        let sig: [u8; SIG_LENGTH] = data.get(start..end)?.try_into().ok()?;
        signatures.push(sig);
    }

    // extractBytes32Array: addresses are consecutive words after the length word.
    let mut addresses = Vec::with_capacity(addr_len);
    for i in 0..addr_len {
        addresses.push(word_at(data, addr_off + i + 1)?);
    }

    let cnt = signatures.len();
    if cnt == 0 || cnt > BATCH_MAX_SIZE || signatures.len() != addresses.len() {
        return Some([0u8; 32]);
    }

    let mut res = [0u8; 32];
    for i in 0..cnt {
        if let Some(recovered) = recover_eth_address(&signatures[i], &hash)
            && recovered == addresses[i][12..32]
        {
            res[i] = 1;
        }
    }
    Some(res)
}

/// Recovers the 20-byte Ethereum address a `0x09`/`0x0a` signature signed for
/// `hash`, replicating java-tron's `recoverAddrBySign` (`PrecompiledContracts`
/// `:371-386`). `Rsv.fromSignature` bumps a bare recovery id below 27 by 27,
/// then `ECDSASignature.validateComponents` (`ECKey.java:923-940`) rejects any
/// `v` outside `{27, 28}` before recovery — so only raw `v ∈ {0, 1, 27, 28}` is
/// accepted (recovery id 0 or 1). The chain-tagged `header >= 31 → -4` branch in
/// `signatureToKeyBytes` is unreachable here because `validateComponents` has
/// already rejected every `v != 27/28`. Returns `None` on any invalid component.
/// The comparison is on the low 20 bytes, matching `DataWord.equalAddressByteArray`.
fn recover_eth_address(sig: &[u8; SIG_LENGTH], hash: &[u8; 32]) -> Option<[u8; 20]> {
    let mut v = sig[64];
    // Rsv.fromSignature: a bare recovery id (< 27) is lifted to the 27/28 form.
    if v < 27 {
        v = v.wrapping_add(27);
    }
    // validateComponents: only v ∈ {27, 28} passes; everything else (raw recid
    // > 1, or chain-tagged 31..34) is rejected before any recovery is attempted.
    if v != 27 && v != 28 {
        return None;
    }
    let recid = v - 27;
    let mut sig64 = [0u8; 64];
    sig64.copy_from_slice(&sig[..64]);
    let word = crypto().secp256k1_ecrecover(&sig64, recid, hash).ok()?;
    let mut addr = [0u8; 20];
    addr.copy_from_slice(&word[12..32]);
    Some(addr)
}

/// Returns the 32-byte word at word index `i` of `data`, or `None` if `data` is
/// shorter than `(i + 1) * 32` bytes (`DataWord.parseArray` drops any trailing
/// sub-word, so we require a full word).
fn word_at(data: &[u8], i: usize) -> Option<[u8; 32]> {
    let start = i.checked_mul(32)?;
    let end = start.checked_add(32)?;
    data.get(start..end)?.try_into().ok()
}

/// Mirrors `DataWord.intValueSafe`: the numeric value of a word, saturated to
/// `i32::MAX` when more than four bytes are significant or the low 32 bits have
/// the sign bit set. Saturated offsets fall out of bounds and are handled as a
/// parse failure upstream, matching java-tron's `ArrayIndexOutOfBounds` catch.
fn word_int_value_safe(word: &[u8; 32]) -> usize {
    let bytes_occupied = 32 - word.iter().take_while(|&&b| b == 0).count();
    let low4 = u32::from_be_bytes([word[28], word[29], word[30], word[31]]);
    if bytes_occupied > 4 || low4 > i32::MAX as u32 { i32::MAX as usize } else { low4 as usize }
}

#[cfg(test)]
mod tests {
    use super::{super::TronEvmFactory, *};
    use alloy_evm::{EthEvmFactory, Evm, EvmEnv, EvmFactory};
    use alloy_primitives::{TxKind, hex};
    use revm::{
        context::{CfgEnv, TxEnv},
        database::{CacheDB, EmptyDB},
        primitives::hardfork::SpecId,
    };

    // The canonical secp256k1 ecrecover vector (also revm's): message hash, v, r,
    // s, and the recovered 20-byte Ethereum address.
    const HASH: &str = "456e9aea5e197a1f1af7a3e85a3212fa4049a3ba34c2289b4c860fc0b0c64ef3";
    const R: &str = "9242685bf161793cc25603c231bc2f568eb630ea16aa137d2664ac8038825608";
    const S: &str = "4f8ae3bd7535248d0bd448298cc2e2071e56992d0774dc340c368ae950852ada";
    const ETH_ADDR: &str = "7156526fbd7a3c72969b54f64e42c10fbb768c8a";

    fn h(s: &str) -> Vec<u8> {
        hex::decode(s).unwrap()
    }

    // ---------------------------------------------------------------------
    // 0x01 ECRecover: 21-byte Tron address form (byte 11 = 0x41).
    // ---------------------------------------------------------------------

    #[test]
    fn ecrecover_returns_tron_21_byte_address_form() {
        // input = hash ‖ v(32, =28) ‖ r ‖ s.
        let input = h(&format!("{HASH}{:064x}{R}{S}", 28));
        let out = tron_ecrecover_run(&input, 3000).unwrap();
        assert_eq!(out.gas_used, 3000, "ECRecover energy is 3000");

        let tron = hex::encode(&out.bytes);
        // 11 zero bytes, then 0x41, then the 20-byte eth address.
        assert_eq!(tron, format!("{}41{ETH_ADDR}", "00".repeat(11)));

        // Contrast: the vanilla revm 0x01 returns the Ethereum form (12 zeros).
        let eth = secp256k1::ec_recover_run(&input, 3000).unwrap();
        assert_eq!(hex::encode(&eth.bytes), format!("{}{ETH_ADDR}", "00".repeat(12)));
        assert_ne!(out.bytes, eth.bytes, "Tron 0x01 must differ from Ethereum 0x01");
        // The only difference is byte 11: 0x41 vs 0x00; the address bytes match.
        assert_eq!(out.bytes[12..32], eth.bytes[12..32]);
        assert_eq!(out.bytes[11], 0x41);
        assert_eq!(eth.bytes[11], 0x00);
    }

    #[test]
    fn ecrecover_invalid_signature_returns_empty() {
        // v = 26 is out of the {27, 28} range -> empty, like java-tron.
        let input = h(&format!("{HASH}{:064x}{R}{S}", 26));
        let out = tron_ecrecover_run(&input, 3000).unwrap();
        assert!(out.bytes.is_empty(), "invalid recovery must yield empty output");
    }

    // ---------------------------------------------------------------------
    // 0x03: double-sha256, not ripemd160.
    // ---------------------------------------------------------------------

    #[test]
    fn tron_0x03_is_double_sha256_not_ripemd() {
        let data = b"abc";
        let out = tron_double_sha256_run(data, 1_000_000).unwrap();
        // sha256(sha256("abc")[0..20]) computed independently with sha2.
        let first = crypto().sha256(data);
        let expected = crypto().sha256(&first[..20]);
        assert_eq!(out.bytes.as_ref(), expected.as_slice());
        assert_eq!(hex::encode(&out.bytes), h_double_sha256_abc());
        assert_eq!(out.gas_used, 600 + 120, "energy 600 + 120/word for one word");

        // Contrast: the real ripemd160 (revm 0x03 / Tron 0x020003) differs.
        let real_ripemd = hash::ripemd160_run(data, 1_000_000).unwrap();
        assert_ne!(out.bytes, real_ripemd.bytes, "0x03 must not be ripemd160");
    }

    fn h_double_sha256_abc() -> String {
        // Independently computed: sha256(sha256("abc")[:20]).
        "6b6ea134869d649e6f52658be1a5691e37db83c6b8b72b0f1b36d4f849929c9e".to_string()
    }

    // ---------------------------------------------------------------------
    // 0x05: TVM Osaka ModExp (TIP-7823 upper bound, TIP-7883 pricing, TIP-871 zero mod).
    // ---------------------------------------------------------------------

    #[test]
    fn modexp_uses_osaka_tip7883_pricing_and_tip7823_bound() {
        // 3^2 mod 5: base_len=exp_len=mod_len=1. Under TIP-7883 / Osaka,
        // minimum energy is 500 (whereas pre-Osaka EIP-198 was 0 and Berlin was 200).
        let input = h(&format!("{:064x}{:064x}{:064x}030205", 1, 1, 1));
        let tron = tron_modexp_run(&input, 1_000_000).unwrap();
        assert_eq!(tron.gas_used, 500, "TIP-7883 / Osaka has a 500 minimum energy floor");
        assert_eq!(tron.bytes.as_ref(), &[4u8], "3^2 mod 5 = 4");

        // TIP-7823: any length > 1024 halts.
        let oversized = h(&format!("{:064x}{:064x}{:064x}", 1025, 1, 1));
        assert!(
            tron_modexp_run(&oversized, 100_000_000).is_err(),
            "TIP-7823 must reject lengths > 1024"
        );
    }

    #[test]
    fn modexp_zero_modulus_returns_modlen_zeros_under_osaka() {
        // TIP-871 / allowTvmOsaka: base_len=exp_len=mod_len=1, mod=00 returns
        // `new byte[modLen]` (one zero byte), matching Ethereum Osaka.
        let input = h(&format!("{:064x}{:064x}{:064x}030200", 1, 1, 1));
        let tron = tron_modexp_run(&input, 1_000_000).unwrap();
        let revm = modexp::osaka_run(&input, 1_000_000).unwrap();
        assert_eq!(tron.bytes.as_ref(), &[0u8], "TIP-871 zero modulus returns mod_len zero bytes");
        assert_eq!(tron.bytes, revm.bytes);
        assert_eq!(tron.gas_used, revm.gas_used);
    }

    #[test]
    fn modexp_zero_result_nonzero_modulus_keeps_modlen() {
        // 0^2 mod 5 = 0: output stays mod_len bytes.
        let input = h(&format!("{:064x}{:064x}{:064x}000205", 1, 1, 1));
        let tron = tron_modexp_run(&input, 1_000_000).unwrap();
        let revm = modexp::osaka_run(&input, 1_000_000).unwrap();
        assert_eq!(tron.bytes, revm.bytes);
        assert_eq!(tron.bytes.len(), 1);
    }

    // ---------------------------------------------------------------------
    // 0x09 BatchValidateSign.
    // ---------------------------------------------------------------------

    /// Builds a standard ABI encoding of
    /// `batchvalidatesign(bytes32 hash, bytes[] signatures, address[] addresses)`
    /// (which java-tron's `extractSigArray` / `extractBytes32Array` decode). Each
    /// signature is exactly 65 bytes, so every element occupies 4 words.
    fn abi_batch(hash: &[u8; 32], entries: &[([u8; 65], [u8; 20])]) -> Vec<u8> {
        let n = entries.len();
        let word_usize = |v: usize| {
            let mut w = [0u8; 32];
            w[24..32].copy_from_slice(&(v as u64).to_be_bytes());
            w
        };
        let mut words: Vec<[u8; 32]> = Vec::new();
        // Head: hash, offset to sigs (0x60), offset to addrs.
        words.push(*hash);
        words.push(word_usize(0x60));
        let addr_off = 96 + (1 + 5 * n) * 32;
        words.push(word_usize(addr_off));
        // Signatures block: length, per-element offsets, then [len ‖ 3 data words].
        words.push(word_usize(n));
        for i in 0..n {
            words.push(word_usize(32 * n + i * 128));
        }
        for (sig, _) in entries {
            words.push(word_usize(SIG_LENGTH));
            let mut buf = [0u8; 96];
            buf[..SIG_LENGTH].copy_from_slice(sig);
            words.push(buf[0..32].try_into().unwrap());
            words.push(buf[32..64].try_into().unwrap());
            words.push(buf[64..96].try_into().unwrap());
        }
        // Addresses block (static elements): length then one word per address.
        words.push(word_usize(n));
        for (_, addr) in entries {
            let mut w = [0u8; 32];
            w[12..32].copy_from_slice(addr);
            words.push(w);
        }
        words.concat()
    }

    fn valid_sig() -> [u8; 65] {
        let mut sig = [0u8; 65];
        sig[..32].copy_from_slice(&h(R));
        sig[32..64].copy_from_slice(&h(S));
        sig[64] = 28; // v; normalized to recid 1.
        sig
    }

    #[test]
    fn batch_validate_sign_flags_matches_and_mismatches() {
        let hash: [u8; 32] = h(HASH).try_into().unwrap();
        let good_addr: [u8; 20] = h(ETH_ADDR).try_into().unwrap();
        let wrong_addr = [0u8; 20];
        let input = abi_batch(&hash, &[(valid_sig(), good_addr), (valid_sig(), wrong_addr)]);

        let out = tron_batch_validate_sign_run(&input, 1_000_000).unwrap();
        // res[0] = 1 (signature recovers to good_addr), res[1] = 0 (wrong addr).
        let mut expected = [0u8; 32];
        expected[0] = 1;
        assert_eq!(out.bytes.as_ref(), &expected, "res=[1,0,0,..]");

        // Energy: 17 words -> ((17 - 5) / 6) * 1500 = 3000.
        assert_eq!(input.len() / 32, 17);
        assert_eq!(out.gas_used, 3000);

        // Contrast: Ethereum's 0x09 is blake2f, which rejects this 544-byte input.
        assert!(
            revm::precompile::blake2::run(&input, 1_000_000).is_err(),
            "eth blake2f must reject the batchvalidatesign calldata"
        );
    }

    #[test]
    fn recover_eth_address_only_accepts_v_27_28_form() {
        let hash: [u8; 32] = h(HASH).try_into().unwrap();
        let expected: [u8; 20] = h(ETH_ADDR).try_into().unwrap();
        let sig_with_v = |v: u8| -> [u8; SIG_LENGTH] {
            let mut sig = [0u8; SIG_LENGTH];
            sig[..32].copy_from_slice(&h(R));
            sig[32..64].copy_from_slice(&h(S));
            sig[64] = v;
            sig
        };

        // v = 28 (recovery id 1) recovers the canonical address; a bare v = 1 is
        // lifted to 28 by Rsv.fromSignature and recovers the same address.
        assert_eq!(recover_eth_address(&sig_with_v(28), &hash), Some(expected));
        assert_eq!(recover_eth_address(&sig_with_v(1), &hash), Some(expected));

        // validateComponents rejects every v ∉ {27, 28}. v = 31 (and v = 4, which
        // normalizes to 31) were previously mis-mapped to recovery id 0 via a
        // chain-tag -4 branch that is unreachable on this java-tron path; they
        // must now return None. Likewise v = 29 (recovery id 2) is out of range.
        assert_eq!(recover_eth_address(&sig_with_v(31), &hash), None);
        assert_eq!(recover_eth_address(&sig_with_v(4), &hash), None);
        assert_eq!(recover_eth_address(&sig_with_v(29), &hash), None);
    }

    #[test]
    fn batch_validate_sign_rejects_chain_tagged_v() {
        // The valid signature with its raw v swapped to 31 must NOT verify:
        // java-tron's validateComponents accepts only v ∈ {27, 28}. Previously
        // the raw 31 recovered with recovery id 0 and could flag a false match.
        let hash: [u8; 32] = h(HASH).try_into().unwrap();
        let good_addr: [u8; 20] = h(ETH_ADDR).try_into().unwrap();
        let mut sig = valid_sig();
        sig[64] = 31;
        let input = abi_batch(&hash, &[(sig, good_addr)]);
        let out = tron_batch_validate_sign_run(&input, 1_000_000).unwrap();
        assert_eq!(out.bytes.as_ref(), &[0u8; 32], "v=31 must not verify (res[0]=0)");

        // Sanity: the same signature with the correct v=28 does verify, so the
        // rejection above is the v-gate, not a broken vector.
        let ok = abi_batch(&hash, &[(valid_sig(), good_addr)]);
        let mut expected = [0u8; 32];
        expected[0] = 1;
        assert_eq!(tron_batch_validate_sign_run(&ok, 1_000_000).unwrap().bytes.as_ref(), &expected);
    }

    #[test]
    fn batch_validate_sign_rejects_malformed_abi_under_tip854() {
        // TIP-854 (allowTvmOsaka): calldata shorter than header (5 words) or whose
        // tail is not a positive multiple of 6 words halts the precompile.
        assert!(
            matches!(
                tron_batch_validate_sign_run(&[0u8; 64], 1_000_000),
                Err(PrecompileHalt::Other(_))
            ),
            "short input must halt under TIP-854"
        );
        // 12 words: tail = 7 words, not divisible by 6.
        assert!(
            matches!(
                tron_batch_validate_sign_run(&vec![0u8; 12 * 32], 1_000_000),
                Err(PrecompileHalt::Other(_))
            ),
            "non-6-word tail must halt under TIP-854"
        );
        // Unaligned bytes (not a multiple of 32).
        assert!(
            matches!(
                tron_batch_validate_sign_run(&vec![0u8; 11 * 32 + 1], 1_000_000),
                Err(PrecompileHalt::Other(_))
            ),
            "unaligned calldata must halt under TIP-854"
        );
    }

    // ---------------------------------------------------------------------
    // 0x0a ValidateMultiSign (TIP-60 + TIP-854).
    // ---------------------------------------------------------------------

    #[test]
    fn validate_multisign_returns_false_and_charges_energy() {
        // Valid TIP-854 ABI framing: 5 header words + 5 item words = 10 words (320 bytes).
        // Energy: ((10 - 5) / 5) * 1500 = 1500. No permission state locally,
        // so the account==null branch returns DATA_FALSE (32 zero bytes).
        let input = vec![0u8; 10 * 32];
        let out = tron_validate_multisign_run(&input, 1_000_000).unwrap();
        assert_eq!(out.bytes.as_ref(), &[0u8; 32]);
        assert_eq!(out.gas_used, 1500);

        // TIP-854 rejects 11 words (tail = 6 words, not divisible by 5).
        assert!(
            matches!(
                tron_validate_multisign_run(&vec![0u8; 11 * 32], 1_000_000),
                Err(PrecompileHalt::Other(_))
            ),
            "11 words fails TIP-854 (tail 6 % 5 != 0)"
        );

        // Contrast: Ethereum's 0x0a is KZG point-eval, which accepts exactly 192
        // input bytes and rejects this 320-byte word-aligned calldata.
        assert!(
            revm::precompile::kzg_point_evaluation::run(&input, 1_000_000).is_err(),
            "eth KZG point-eval must reject the validatemultisign calldata"
        );
    }

    // ---------------------------------------------------------------------
    // OOG halts are non-fatal (never Err(PrecompileError)).
    // ---------------------------------------------------------------------

    #[test]
    fn insufficient_gas_halts_not_fatally() {
        // Each core returns Ok(halt) rather than Err(PrecompileError).
        assert!(matches!(
            PrecompileOutput::from_eth_result(tron_double_sha256_run(b"abc", 1), 0).status,
            revm::precompile::PrecompileStatus::Halt(PrecompileHalt::OutOfGas)
        ));
        assert!(matches!(
            PrecompileOutput::from_eth_result(
                tron_ecrecover_run(&h(&format!("{HASH}{:064x}{R}{S}", 28)), 1),
                0
            )
            .status,
            revm::precompile::PrecompileStatus::Halt(PrecompileHalt::OutOfGas)
        ));
    }

    // ---------------------------------------------------------------------
    // End-to-end: the injection actually overrides revm's precompiles inside
    // TronEvmFactory. These exercise inject_tron_extensions, not just the cores.
    // ---------------------------------------------------------------------

    fn spec_env(spec: SpecId) -> EvmEnv {
        EvmEnv { cfg_env: CfgEnv::new_with_spec(spec), ..Default::default() }
    }

    fn cancun_env() -> EvmEnv {
        spec_env(SpecId::CANCUN)
    }

    /// Creation bytecode that STATICCALLs precompile `address` with `input`
    /// (stored from memory 0) and RETURNs its returndata verbatim, so a creation
    /// tx's `output()` is the precompile output.
    fn staticcall_creation(address: Address, input: &[u8]) -> Vec<u8> {
        let mut code: Vec<u8> = Vec::new();
        // Store the input word by word (last word zero-padded).
        let mut offset = 0usize;
        for chunk in input.chunks(32) {
            let mut word = [0u8; 32];
            word[..chunk.len()].copy_from_slice(chunk);
            code.push(0x7f); // PUSH32 word
            code.extend_from_slice(&word);
            code.push(0x61); // PUSH2 offset (>1 byte once inputs exceed 256 bytes)
            code.extend_from_slice(&(offset as u16).to_be_bytes());
            code.push(0x52); // MSTORE
            offset += 32;
        }
        // STATICCALL(gas, address, argsOffset=0, argsLen=input.len, retOff=0, retLen=0).
        code.push(0x5f); // PUSH0 retLen
        code.push(0x5f); // PUSH0 retOffset
        code.push(0x61); // PUSH2 argsLen
        code.extend_from_slice(&(input.len() as u16).to_be_bytes());
        code.push(0x5f); // PUSH0 argsOffset
        code.push(0x73); // PUSH20 address
        code.extend_from_slice(address.as_slice());
        code.push(0x5a); // GAS
        code.push(0xfa); // STATICCALL
        code.push(0x50); // POP success
        // RETURNDATACOPY(dest=0, offset=0, size=RETURNDATASIZE); RETURN(0, RETURNDATASIZE).
        code.push(0x3d); // RETURNDATASIZE (size)
        code.push(0x5f); // PUSH0 (returndata offset)
        code.push(0x5f); // PUSH0 (dest offset)
        code.push(0x3e); // RETURNDATACOPY
        code.push(0x3d); // RETURNDATASIZE
        code.push(0x5f); // PUSH0 (mem offset)
        code.push(0xf3); // RETURN
        code
    }

    fn create_tx(bytecode: Vec<u8>) -> TxEnv {
        TxEnv {
            kind: TxKind::Create,
            data: bytecode.into(),
            gas_limit: 10_000_000,
            ..Default::default()
        }
    }

    fn tron_precompile_output(address: Address, input: &[u8]) -> Vec<u8> {
        let mut evm = TronEvmFactory.create_evm(CacheDB::<EmptyDB>::default(), cancun_env());
        let out = evm.transact_raw(create_tx(staticcall_creation(address, input))).unwrap();
        assert!(out.result.is_success(), "tron staticcall must succeed: {:?}", out.result);
        out.result.output().unwrap().to_vec()
    }

    fn eth_precompile_output(address: Address, input: &[u8]) -> Vec<u8> {
        let mut evm =
            EthEvmFactory::default().create_evm(CacheDB::<EmptyDB>::default(), cancun_env());
        let out = evm.transact_raw(create_tx(staticcall_creation(address, input))).unwrap();
        assert!(out.result.is_success(), "eth staticcall must succeed: {:?}", out.result);
        out.result.output().unwrap().to_vec()
    }

    /// STATICCALLs `address` at `spec` through the Tron factory and returns the
    /// `(returndata, total gas used)` pair, so tests can compare a missing
    /// precompile against a plain empty-account call.
    fn tron_call(spec: SpecId, address: Address, input: &[u8]) -> (Vec<u8>, u64) {
        let mut evm = TronEvmFactory.create_evm(CacheDB::<EmptyDB>::default(), spec_env(spec));
        let out = evm.transact_raw(create_tx(staticcall_creation(address, input))).unwrap();
        assert!(out.result.is_success(), "tron staticcall-creation must succeed: {:?}", out.result);
        (out.result.output().unwrap().to_vec(), out.result.tx_gas_used())
    }

    /// The [`tron_call`] counterpart on the vanilla Ethereum factory.
    fn eth_call(spec: SpecId, address: Address, input: &[u8]) -> (Vec<u8>, u64) {
        let mut evm =
            EthEvmFactory::default().create_evm(CacheDB::<EmptyDB>::default(), spec_env(spec));
        let out = evm.transact_raw(create_tx(staticcall_creation(address, input))).unwrap();
        assert!(out.result.is_success(), "eth staticcall-creation must succeed: {:?}", out.result);
        (out.result.output().unwrap().to_vec(), out.result.tx_gas_used())
    }

    #[test]
    fn e2e_0x03_override_takes_effect_in_tron_evm() {
        // Through the full TronEvmFactory, 0x03 is double-sha256; through vanilla
        // revm it is ripemd160. Same address, different result: proves the
        // clamped map installs the Tron core in place of revm's default set.
        let data = b"abc";
        let tron = tron_precompile_output(RIPEMD160_BROKEN, data);
        assert_eq!(hex::encode(&tron), h_double_sha256_abc());

        let eth = eth_precompile_output(RIPEMD160_BROKEN, data);
        let first = crypto().sha256(data);
        assert_eq!(hex::encode(&crypto().ripemd160(data)[..]), hex::encode(&eth[..]));
        assert_ne!(tron, eth, "TronEvmFactory 0x03 must override revm ripemd160");
        let _ = first;
    }

    #[test]
    fn e2e_0x01_override_takes_effect_in_tron_evm() {
        let input = h(&format!("{HASH}{:064x}{R}{S}", 28));
        let tron = tron_precompile_output(ECRECOVER, &input);
        assert_eq!(hex::encode(&tron), format!("{}41{ETH_ADDR}", "00".repeat(11)));

        let eth = eth_precompile_output(ECRECOVER, &input);
        assert_eq!(hex::encode(&eth), format!("{}{ETH_ADDR}", "00".repeat(12)));
        assert_ne!(tron, eth);
    }

    #[test]
    fn e2e_0x09_overrides_blake2f_in_tron_evm() {
        // Address 0x09 is blake2f on Ethereum but BatchValidateSign on Tron.
        let hash: [u8; 32] = h(HASH).try_into().unwrap();
        let good_addr: [u8; 20] = h(ETH_ADDR).try_into().unwrap();
        let input = abi_batch(&hash, &[(valid_sig(), good_addr)]);
        let tron = tron_precompile_output(BATCH_VALIDATE_SIGN, &input);
        let mut expected = [0u8; 32];
        expected[0] = 1;
        assert_eq!(tron, expected, "Tron 0x09 recovers and matches -> res[0]=1");

        // Ethereum's blake2f rejects this input, so the STATICCALL fails and
        // returndata is empty.
        let eth = eth_precompile_output(BATCH_VALIDATE_SIGN, &input);
        assert!(eth.is_empty(), "eth blake2f rejects the input -> empty returndata");
    }

    #[test]
    fn e2e_0x0a_overrides_kzg_in_tron_evm() {
        // Address 0x0a is KZG point-eval on Ethereum but ValidateMultiSign on Tron.
        // The 320-byte (10-word, TIP-854 valid) all-zero calldata charges 1500 energy
        // and, with no local permission state, returns DATA_FALSE (32 zero bytes).
        let input = vec![0u8; 10 * 32];
        let tron = tron_precompile_output(VALIDATE_MULTISIGN, &input);
        assert_eq!(tron, [0u8; 32], "Tron 0x0a returns the DATA_FALSE word");

        // Ethereum's KZG point-eval requires exactly 192 input bytes, so it rejects
        // this 320-byte input: the STATICCALL fails and returndata is empty.
        let eth = eth_precompile_output(VALIDATE_MULTISIGN, &input);
        assert!(eth.is_empty(), "eth KZG point-eval rejects the input -> empty returndata");
        assert_ne!(tron, eth, "TronEvmFactory 0x0a must override revm KZG point-eval");
    }

    #[test]
    fn e2e_0x100_p256_verify_osaka_works_in_tron_evm() {
        // Canonical secp256r1 vector (TIP-7951 / RIP-7212): 160 bytes -> 32-byte `1`.
        let valid_input = h(
            "4cee90eb86eaa050036147a12d49004b6b9c72bd725d39d4785011fe190f0b4d\
             a73bd4903f0ce3b639bbbf6e8e80d16931ff4bcf5993d58468e8fb19086e8cac\
             36dbcd03009df8c59286b162af3bd7fcc0450c9aa81be5d10d312af6c66b1d60\
             4aebd3099c618202fcfe16ae7770b0c49ab5eadf74b754204a3bb6060e44eff3\
             7618b065f9832de4ca6ca971a7a1adc826d0f7c00181a5fb2ddf79ae00b4e10e",
        );
        let out = secp256r1::p256_verify_osaka(&valid_input, 6900).unwrap();
        assert_eq!(out.gas_used, 6900, "TIP-7951 energy cost is 6900");

        let mut expected = [0u8; 32];
        expected[31] = 1;
        let tron = tron_precompile_output(P256_VERIFY, &valid_input);
        assert_eq!(tron, expected, "Tron 0x100 verifies valid secp256r1 signature");

        // Invalid signature (corrupted first byte) yields empty output without reverting.
        let mut bad_input = valid_input;
        bad_input[0] ^= 0xff;
        let tron_bad = tron_precompile_output(P256_VERIFY, &bad_input);
        assert!(tron_bad.is_empty(), "invalid secp256r1 signature returns empty bytes");
    }

    // ---------------------------------------------------------------------
    // Precompile clamp: the Tron map is exactly the java-tron set, so no
    // Ethereum-only precompile (BLS12-381) leaks in for any config evm_version.
    // ---------------------------------------------------------------------

    #[test]
    fn tron_precompiles_map_is_exactly_the_java_tron_set() {
        use std::collections::BTreeSet;

        let map = tron_precompiles_map();
        let got: BTreeSet<Address> = map.addresses().copied().collect();

        // Expected = every address tron_precompiles() installs (0x01-0x0a,
        // 0x100 P256Verify, 0x020003/0x020009, and the 21 stubs).
        let expected: BTreeSet<Address> =
            tron_precompiles().iter().map(|p| *p.address()).collect();
        assert_eq!(got, expected, "clamped map must be exactly tron_precompiles()");

        // It must also equal the trace label book: every label address
        // is in the map and the map carries no address the labels lack.
        let labels: BTreeSet<Address> = foundry_evm_networks::tron::TRON_PRECOMPILES
            .iter()
            .map(|(_, address)| *address)
            .collect();
        assert_eq!(got, labels, "map addresses must match the TRON_PRECOMPILES label set");
        assert_eq!(got.len(), 34, "the java-tron TVM Osaka set is 34 addresses");

        // P256Verify (0x100) is active under TVM Osaka (TIP-7951).
        assert!(got.contains(&P256_VERIFY), "P256Verify 0x100 must be present under TVM Osaka");

        // BLS12-381 (0x0b-0x11) remains absent on TRON by construction.
        for id in 0x0bu8..=0x11 {
            assert!(
                !got.contains(&Address::with_last_byte(id)),
                "BLS12-381 precompile 0x{id:02x} must be absent from the Tron map"
            );
        }
    }

    #[test]
    fn tron_factory_omits_bls12_381_precompiles() {
        let bls_g1add = Address::with_last_byte(0x0b);
        // A definitely-non-precompile control address (an empty account on both
        // factories at every spec).
        let control = Address::with_last_byte(0x7f);

        // Valid-for-Ethereum input: G1ADD wants 256 bytes (point at infinity + itself).
        let bls_input = [0u8; 256];

        // On the Tron factory BLS12-381 is not a precompile at ANY spec:
        // a STATICCALL behaves exactly like a call to an empty account.
        for spec in [SpecId::CANCUN, SpecId::OSAKA] {
            let bls = tron_call(spec, bls_g1add, &bls_input);
            let ctrl_bls = tron_call(spec, control, &bls_input);
            assert!(bls.0.is_empty(), "tron 0x0b must return empty output at {spec:?}");
            assert_eq!(bls, ctrl_bls, "tron 0x0b must match an empty-account call at {spec:?}");
        }

        // Contrast on Ethereum-Osaka, where 0x0b (BLS G1ADD) IS a precompile.
        let (eth_bls_out, _) = eth_call(SpecId::OSAKA, bls_g1add, &bls_input);
        assert_eq!(eth_bls_out.len(), 128, "eth-osaka 0x0b (BLS G1ADD) returns a 128-byte point");
    }
}
