//! BCPack texture decoding via Sergey Aksenov's fast-bcpack (vodka#470).
//! BC2 needs separate tables that the title does not use.

pub use fast_bcpack::TABLES_SIZE;
use crate::legacy::bcpack as reference;
use fast_bcpack::Error;
use fast_bcpack::{bc6h, bc7, format::Mode, rans};

const BUILTIN: &[u8] = include_bytes!("legacy/bcpack-tables.bin");

/// Keep the exact PIVO 0.1.5 source and table bytes hashed by the decoded-texture
/// store. The frozen source doubles as the test oracle. A decoder change that
/// alters output must change this identity, even if the tables stay the same.
pub const IDENTITY: [&[u8]; 3] = reference::IDENTITY;

/// Retain the dictionary A/B switch and its separate storage identity.
pub fn old_bc7_reading() -> bool {
    std::env::var_os("LARP_BCPACK_OLD_BC7").is_some_and(|v| v == "1")
}

pub struct Tables(fast_bcpack::Tables, Option<reference::Tables>);

impl Tables {
    pub fn builtin() -> Result<Self, String> {
        Self::parse(BUILTIN)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        Self::parse_with(bytes, old_bc7_reading())
    }

    pub fn parse_with(bytes: &[u8], old_bc7: bool) -> Result<Self, String> {
        let legacy = if std::env::var("LARP_BCPACK_BC7").as_deref() == Ok("off") {
            Some(reference::Tables::parse_with(bytes, old_bc7).map_err(|e| e.to_string())?)
        } else { None };
        if !old_bc7 || bytes.len() != TABLES_SIZE {
            return fast_bcpack::Tables::parse(bytes).map(|t| Self(t, legacy)).map_err(|e| e.to_string());
        }
        // The legacy reader skipped the first i16 after the two widths and
        // zero-filled the last index. Apply this before width normalization.
        const INDICES: usize = 50 + 2;
        const ENTRY: usize = INDICES + 32 * 2;
        let mut bytes = bytes.to_vec();
        for entry in bytes[TABLES_SIZE - 255 * ENTRY..].chunks_exact_mut(ENTRY) {
            entry.copy_within(INDICES + 2.., INDICES);
            entry[ENTRY - 2..].fill(0);
        }
        fast_bcpack::Tables::parse(&bytes).map(|t| Self(t, legacy)).map_err(|e| e.to_string())
    }
}

/// Decode as many blocks as fit in `dst`, ignoring trailing source bytes.
pub fn decode(bc: u8, src: &[u8], dst: &mut [u8], tables: &Tables) -> Result<(), String> {
    if bc == 7 && let Some(legacy) = &tables.1 {
        return reference::decode(bc, src, dst, legacy).map_err(|e| e.to_string());
    }
    match fast_bcpack::decode(bc, src, dst, &tables.0) {
        Err(error) if matches!(bc, 6 | 7) && !dst.is_empty() && dst.len().is_multiple_of(16) => {
            decode_controls(bc, src, dst, &tables.0, error)
        }
        result => result,
    }.map_err(|e| e.to_string())
}

/// The reference ignores BC7's reserved control bit. It also writes the
/// valid prefix before reporting an undefined BC6H/BC7 control, but never
/// writes anything on entropy errors. Only retry these formats on failure.
#[cold]
fn decode_controls(
    bc: u8,
    src: &[u8],
    dst: &mut [u8],
    tables: &fast_bcpack::Tables,
    error: Error,
) -> Result<(), Error> {
    let mode = if bc == 6 { Mode::Bc6h } else { Mode::Bc7 };
    let Ok(mut lanes) = rans::decode_slice(src, mode.alphabet_bits(), dst.len() / 8) else {
        return Err(error);
    };
    let invalid = lanes.lane(15).chunks_exact(2).position(|pair| {
        if bc == 6 {
            pair[0] >= 14
        } else {
            tables.bc7.control[bc7::control_code(pair[0], pair[1])].is_none()
        }
    });
    if let Some(block) = invalid {
        if block == 0 {
            return Err(error);
        }
        // Compact the lane-major symbols to just the preceding blocks.
        let keep = block * 2;
        for lane in 1..lanes.lanes {
            let start = lane * lanes.target;
            lanes.symbols.copy_within(start..start + keep, lane * keep);
        }
        lanes.target = keep;
        lanes.symbols.truncate(lanes.lanes * keep);
    }
    let blocks = if bc == 6 {
        bc6h::assemble(&lanes, &tables.bc6h)?.blocks
    } else {
        bc7::assemble(&lanes, &tables.bc7).blocks
    };
    dst[..blocks.len()].copy_from_slice(&blocks);
    if invalid.is_some() {
        Err(error)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod parity;
