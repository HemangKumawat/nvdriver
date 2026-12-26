//! Selected GV100 legacy FECS027605/GPCCS029864 image assembly. Caller retains
//! the actual selected netlist/decoded firmware owners. Bytes/signatures here
//! are NOT authenticated and provide no WPR/Falcon readiness authority.
use super::gr_images::{Engine, Images};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Fecs,
    Gpccs,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Variant,
    Architecture,
    Metadata,
    Bootloader,
    Signature,
    Bounds,
    Overflow,
    Entry,
}
#[derive(Clone, Copy)]
pub struct Assets<'a> {
    pub bootloader: &'a [u8],
    pub metadata: &'a [u8],
    pub signature: &'a [u8],
}
#[derive(Clone, Copy)]
pub struct Signature<'a> {
    bytes: &'a [u8],
}
impl<'a> Signature<'a> {
    /// Actual192-byte lsf_signature_v1: keys64, present/ID/version/depcount24,
    ///11dependency pairs88 and KDF16. Parsing never authenticates these fields.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        if bytes.len() != 192 {
            return Err(Error::Signature);
        }
        let signature = Self { bytes };
        if signature.word(84) > 11 {
            return Err(Error::Signature);
        }
        Ok(signature)
    }
    fn word(&self, offset: usize) -> u32 {
        crate::le::idx::u32(self.bytes, offset)
    }
    pub fn bytes(&self) -> &'a [u8] {
        self.bytes
    }
    pub fn falcon_id(&self) -> u32 {
        self.word(72)
    }
    pub fn version(&self) -> u32 {
        self.word(80)
    }
    pub fn supports_versioning(&self) -> u32 {
        self.word(76)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub bootloader_bytes: u32,
    pub virtual_entry: u32,
    pub code_bytes: u32,
    pub data_bytes: u32,
    pub total_bytes: u32,
}
fn align256(bytes: usize) -> Result<u32, Error> {
    u32::try_from(bytes)
        .ok()
        .and_then(|n| n.checked_add(255))
        .map(|n| n & !255)
        .ok_or(Error::Overflow)
}
/// Original005835's constructed LSFM190 property. HAL35 returnsfalse. This
/// numeric property is not GSP presence, nor a fabricated initialized owner.
pub fn constructed_lsfm_mode(chip_hal: u16) -> bool {
    let bit = u32::from(chip_hal & 31);
    match chip_hal >> 5 {
        1 => (0xf9f8f800u32 >> bit) & 1 != 0,
        2 => (0xfe6u32 >> bit) & 1 != 0,
        _ => false,
    }
}
pub struct Plan<'a> {
    layout: Layout,
    signature: Signature<'a>,
    engine: Engine<'a>,
    bootloader: &'a [u8],
}
impl<'a> Plan<'a> {
    pub fn layout(&self) -> Layout {
        self.layout
    }
    pub fn signature(&self) -> Signature<'a> {
        self.signature
    }
    /// Only the verified normal HAL35/slot3/Falcon6501/LSFM190false route is
    /// admitted. Other variants need their real selected assets, not a fallback.
    #[inline(never)]
    pub fn selected_gv100(
        images: &Images<'a>,
        kind: Kind,
        assets: Assets<'a>,
        actual_falcon_650: u32,
        actual_lsfm_190: bool,
    ) -> Result<Self, Error> {
        if images.netlist_slot != 3 || actual_lsfm_190 {
            return Err(Error::Variant);
        }
        if actual_falcon_650 != 1 {
            return Err(Error::Architecture);
        }
        let (engine, code_id, data_id, falcon_id) = match kind {
            Kind::Fecs => (images.fecs, 1, 0, 2),
            Kind::Gpccs => (images.gpccs, 3, 2, 3),
        };
        if engine.instructions.region.id != code_id || engine.data.region.id != data_id {
            return Err(Error::Architecture);
        }
        if assets.metadata.len() != 24 {
            return Err(Error::Metadata);
        }
        let entry = crate::le::idx::u32(assets.metadata, 0).wrapping_shl(8);
        let declared = crate::le::idx::u32(assets.metadata, 12);
        let bootloader_bytes = align256(declared as usize)?;
        if bootloader_bytes == 0 || assets.bootloader.len() < bootloader_bytes as usize {
            return Err(Error::Bootloader);
        }
        let code_bytes = align256(engine.instructions.region.bytes.len())?;
        let data_bytes = align256(engine.data.region.bytes.len())?;
        if code_bytes == 0 || data_bytes == 0 {
            return Err(Error::Bounds);
        }
        // Original FECS validates this; GPCCS has a different IMEM overlay layout.
        if kind == Kind::Fecs && entry < code_bytes {
            return Err(Error::Entry);
        }
        let total_bytes = bootloader_bytes
            .checked_add(code_bytes)
            .and_then(|n| n.checked_add(data_bytes))
            .ok_or(Error::Overflow)?;
        let signature = Signature::parse(assets.signature)?;
        if signature.falcon_id() != falcon_id {
            return Err(Error::Signature);
        }
        Ok(Self {
            layout: Layout {
                bootloader_bytes,
                virtual_entry: entry,
                code_bytes,
                data_bytes,
                total_bytes,
            },
            signature,
            engine,
            bootloader: &assets.bootloader[..bootloader_bytes as usize],
        })
    }
    pub fn assemble(&self, output: &mut [u8]) -> Result<(), Error> {
        let output = output
            .get_mut(..self.layout.total_bytes as usize)
            .ok_or(Error::Bounds)?;
        crate::le::idx::zero(output);
        crate::le::idx::copy(
            &mut output[..self.layout.bootloader_bytes as usize],
            self.bootloader,
        );
        let code = self.layout.bootloader_bytes as usize;
        let data = code + self.layout.code_bytes as usize;
        crate::le::idx::copy(
            &mut output[code..code + self.engine.instructions.region.bytes.len()],
            self.engine.instructions.region.bytes,
        );
        crate::le::idx::copy(
            &mut output[data..data + self.engine.data.region.bytes.len()],
            self.engine.data.region.bytes,
        );
        Ok(())
    }
}
