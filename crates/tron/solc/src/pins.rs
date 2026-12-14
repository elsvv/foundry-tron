//! Pinned sha256 checksums for native tron-solc release binaries.
//!
//! Source: `https://tronprotocol.github.io/solc-bin/{platform}/list.json`,
//! platform ∈ {`linux-amd64`, `linux-arm64`, `macosx-amd64`, `windows-amd64`}.
//! The `0.8.25`–`0.8.27` pins were fetched 2026-07-12; the `0.8.23` / `0.8.24`
//! pins were fetched 2026-07-16; the `0.8.28` pins were fetched 2026-07-23; the
//! `0.8.29`–`0.8.33` pins (there is no `0.8.32` release) and native
//! `linux-arm64` pins (`0.8.31+`) were fetched 2026-12-14. The list is a
//! checksum table only (no download URLs); the binaries themselves come from
//! the GitHub releases of `tronprotocol/solidity` (tag `tv_{version}`).
//!
//! Versions released after this toolchain shipped are not pinned here; they are
//! resolved at runtime from the same live `list.json` (see `resolve_via_list`),
//! sha256-verified against that list's own checksum.
//!
//! macOS ARM is served by the universal fat `solc-macos` binary, whose
//! checksum lives under the `macosx-amd64` list. Native Linux ARM64 builds
//! (`solc-static-linux-arm`, `linux-arm64` list) shipped starting with
//! `0.8.31`, so earlier versions have no `linux-arm64` pin.
//!
//! Cross-checked: the `0.8.27` / `macosx-amd64` pin equals the sha256 of the
//! manually installed Stage-1 binary at `~/.foundry-tron/solc/tron-solc-0.8.27`.

/// A single pinned checksum, keyed by semantic version and solc-bin platform.
pub(crate) struct Pin {
    /// Semantic version string, e.g. `"0.8.27"`.
    pub version: &'static str,
    /// solc-bin platform key, e.g. `"macosx-amd64"`.
    pub platform: &'static str,
    /// Lowercase hex sha256 of the release binary, without a `0x` prefix.
    pub sha256: &'static str,
}

/// A pinned solc long version (`<version>+commit.<8hex>`), keyed by semantic
/// version. Platform-independent, so it is tracked separately from [`Pin`].
///
/// The value is exactly `builds[].longVersion` from the same
/// `tronprotocol.github.io/solc-bin/{platform}/list.json` used for the checksum
/// table. TronScan's contract-verification `compiler` field wants this form
/// prefixed with `tron_v` (e.g. `tron_v0.8.25+commit.77bd169f`), because the
/// native `tron-solc` resolver skips the `solc --version` exec and so never
/// captures the commit itself.
pub(crate) struct LongVersion {
    /// Semantic version string, e.g. `"0.8.27"`.
    pub version: &'static str,
    /// Full solc long version, e.g. `"0.8.27+commit.19164bed"`.
    pub long_version: &'static str,
}

/// Embedded long-version table for the supported tron-solc versions.
///
/// Source: `list.json` `builds[].longVersion` (0.8.25/0.8.26/0.8.27 fetched
/// 2026-07-14; 0.8.23/0.8.24 fetched 2026-07-16; 0.8.28 fetched 2026-07-23;
/// 0.8.29/0.8.30/0.8.31/0.8.33 fetched 2026-12-14).
/// The 0.8.25 entry is
/// additionally confirmed live: TronScan stores
/// `compiler="tron_v0.8.25+commit.77bd169f"` for the verified mainnet contract
/// `TMv7hAfswe2EvXG4nUeNFGEgNWE8Joedtu`.
pub(crate) const LONG_VERSIONS: &[LongVersion] = &[
    LongVersion { version: "0.8.23", long_version: "0.8.23+commit.8ed33446" },
    LongVersion { version: "0.8.24", long_version: "0.8.24+commit.7d902c66" },
    LongVersion { version: "0.8.25", long_version: "0.8.25+commit.77bd169f" },
    LongVersion { version: "0.8.26", long_version: "0.8.26+commit.733b4d28" },
    LongVersion { version: "0.8.27", long_version: "0.8.27+commit.19164bed" },
    LongVersion { version: "0.8.28", long_version: "0.8.28+commit.9c4253d2" },
    LongVersion { version: "0.8.29", long_version: "0.8.29+commit.c4efc248" },
    LongVersion { version: "0.8.30", long_version: "0.8.30+commit.343938e7" },
    LongVersion { version: "0.8.31", long_version: "0.8.31+commit.c2812a3d" },
    LongVersion { version: "0.8.33", long_version: "0.8.33+commit.b6af945a" },
];

/// Embedded checksum table for the supported tron-solc versions and platforms.
pub(crate) const PINS: &[Pin] = &[
    // linux-amd64 (solc-static-linux, x86_64).
    Pin {
        version: "0.8.23",
        platform: "linux-amd64",
        sha256: "40f5145ef352bc139acfcc0e257db67a80de1dcdc018d1762d584dff866faa6c",
    },
    Pin {
        version: "0.8.24",
        platform: "linux-amd64",
        sha256: "82605d2d64d9bcc2ab0b7608d192463de009a8ece6032058d4cbdbefbde87e78",
    },
    Pin {
        version: "0.8.25",
        platform: "linux-amd64",
        sha256: "203573476b68e657d274fffc6713214497881439039f2c74a9c64fe9e8a58ccf",
    },
    Pin {
        version: "0.8.26",
        platform: "linux-amd64",
        sha256: "98a0df6518346d07f13ec151f64bed48f4df9dd01fbfd81018f9485a374f8edd",
    },
    Pin {
        version: "0.8.27",
        platform: "linux-amd64",
        sha256: "7a3dfc3d987bbe447c0eba89e5fd89a1fc053e8629799e167810367196a3281e",
    },
    Pin {
        version: "0.8.28",
        platform: "linux-amd64",
        sha256: "0eba121b08e9fbc1019e71bb6d36467a7f653929af9f51a793a17688d859f856",
    },
    Pin {
        version: "0.8.29",
        platform: "linux-amd64",
        sha256: "7188205993df83bdf31e870779b252a437bec048714404230f401e5f0fbc2220",
    },
    Pin {
        version: "0.8.30",
        platform: "linux-amd64",
        sha256: "dd5c34fdfd628f2009510e9ffebf544899c391c3a56b0a6d2d31dc6842b83834",
    },
    Pin {
        version: "0.8.31",
        platform: "linux-amd64",
        sha256: "fa664fe58fb300ead5fb7ffda7bf75bc0b0db03fcb6f1686a53edaa16b6a9a91",
    },
    Pin {
        version: "0.8.33",
        platform: "linux-amd64",
        sha256: "4886a3cdee40b8d57972a8694bdfe4b50c629173bc2f797fe25bc43cf2c9c090",
    },
    // linux-arm64 (solc-static-linux-arm, aarch64; shipped starting with 0.8.31).
    Pin {
        version: "0.8.31",
        platform: "linux-arm64",
        sha256: "8388ebaba91254f2be08c334fb0d853ec6f9745797fbd5db9f952cec18a88991",
    },
    Pin {
        version: "0.8.33",
        platform: "linux-arm64",
        sha256: "7ec41ad7f6a0a5741a8263f555622402d7ed2b088b3d9ad6cd4f31a277484b64",
    },
    // macosx-amd64 (solc-macos, universal fat binary covering arm64 + x86_64).
    Pin {
        version: "0.8.23",
        platform: "macosx-amd64",
        sha256: "0397a9dfc52667a36f6020f5f99977114ebda4758bc49b246d622fd727a72058",
    },
    Pin {
        version: "0.8.24",
        platform: "macosx-amd64",
        sha256: "9bdddd9e9afd96eabada84cb9cafe7b6bf5d6bb101e08019ce1d103824a561ed",
    },
    Pin {
        version: "0.8.25",
        platform: "macosx-amd64",
        sha256: "36876c7e98c192584a99974905fc5f90c60540beb9776ee4a437f5a9d3aec707",
    },
    Pin {
        version: "0.8.26",
        platform: "macosx-amd64",
        sha256: "1776deae651ebbf9aa2e536d1d1f9b8a3bcf63b45b9fb5f7206602a9b89bd350",
    },
    Pin {
        version: "0.8.27",
        platform: "macosx-amd64",
        sha256: "9e369b442b3a835320cf1450a21ce5e8acf0d319a50d10a10a2001aac7ce17aa",
    },
    Pin {
        version: "0.8.28",
        platform: "macosx-amd64",
        sha256: "e492e14fd3da07e65830c1189758ac34f8a3f06c3f59df42f5c5f6a744e0dbd2",
    },
    Pin {
        version: "0.8.29",
        platform: "macosx-amd64",
        sha256: "37e4469a8d06b8d04ef5f44f7ffec52efd010a7986709923717c1e9cc70e02dd",
    },
    Pin {
        version: "0.8.30",
        platform: "macosx-amd64",
        sha256: "a1f992308eec8085da9dc7cde8911ff7f42f40f44381a51bd174ef7278389f6f",
    },
    Pin {
        version: "0.8.31",
        platform: "macosx-amd64",
        sha256: "a29ada19f85fbcb42e910b797b6672f6e47add7320c5cd227a72aeb6d1d08061",
    },
    Pin {
        version: "0.8.33",
        platform: "macosx-amd64",
        sha256: "dca2e0b0d29af15c4a63a299ee24ccb517c5c042f0d44b5a01fa7853eaa9887a",
    },
    // windows-amd64 (solc-windows.exe).
    Pin {
        version: "0.8.23",
        platform: "windows-amd64",
        sha256: "8723f35f2e609bf488fd958300e30800f96e8ab8f43365ec00ca0367ea18cea9",
    },
    Pin {
        version: "0.8.24",
        platform: "windows-amd64",
        sha256: "35957118ebcb217903138e65fa1ded0a8dceffe6994d2ba7554c92cee81dad0a",
    },
    Pin {
        version: "0.8.25",
        platform: "windows-amd64",
        sha256: "f57a89ee2b34f00ac30d147d9b2b34749df129921ea0b55794809c09448fd99d",
    },
    Pin {
        version: "0.8.26",
        platform: "windows-amd64",
        sha256: "bbb9e290265494e8ec9c31482b42e8bc4310d71bb37bb773bc97524b12d52d2a",
    },
    Pin {
        version: "0.8.27",
        platform: "windows-amd64",
        sha256: "6c387a01ac81ad044c0f37816c059828c1080cc38f5882fd1f08d58f990ac7e0",
    },
    Pin {
        version: "0.8.28",
        platform: "windows-amd64",
        sha256: "000b24310f0b849d886b280908fde4c2dd63658bca3ffb4909ac7d9c6ab647e9",
    },
    Pin {
        version: "0.8.29",
        platform: "windows-amd64",
        sha256: "16bf680644d4af05c845ffef1f8838e2c91c7501209de7e36ca1cb3c88da4d17",
    },
    Pin {
        version: "0.8.30",
        platform: "windows-amd64",
        sha256: "d10b4717d6dc8151907d911da8f525ff4415741698bbc11ac45560eac2a0d4db",
    },
    Pin {
        version: "0.8.31",
        platform: "windows-amd64",
        sha256: "e1a682e4153f17969349ea4b5b19f2cb37d20e8dedf8200fc61f87549a80ac62",
    },
    Pin {
        version: "0.8.33",
        platform: "windows-amd64",
        sha256: "65434eb5853db54d75734a2ab0b92ad83ea09485b11ee0672796293ae69a1176",
    },
];
