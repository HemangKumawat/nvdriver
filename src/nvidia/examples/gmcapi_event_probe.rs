//! Offline probe consuming C-generated event bytes; never accesses a GPU.
use nv_rs_abi::NvStatus;
use nv_rs_core::gpu::{gmcapi_boot as boot, gsp_rpc::GmcApiHeader, registers::RegisterIo};
use std::io::{self, BufRead};
#[derive(Default)]
struct Io {
    writes: Vec<(u32, u32)>,
    time: u64,
}
impl RegisterIo for Io {
    fn read32(&mut self, r: u32) -> Result<u32, NvStatus> {
        Ok(match r {
            0x110040 => 0x80000000,
            0x1100f4 => 0x80000400,
            0x111668 => 0x11,
            0x110118 => 2,
            0x110100 => 0x10,
            0x1180f8 => 0x04000000,
            0x111388 => 0x80,
            _ => 0,
        })
    }
    fn write32(&mut self, r: u32, v: u32) -> Result<(), NvStatus> {
        if [
            0x110600, 0x110110, 0x110128, 0x110114, 0x11011c, 0x110118, 0x111210, 0x11119c,
            0x111198, 0x111180, 0x110104,
        ]
        .contains(&r)
        {
            self.writes.push((r - 0x110000, v));
        }
        Ok(())
    }
}
impl boot::BootIo for Io {
    fn now_us(&self) -> u64 {
        self.time
    }
    fn delay_us(&mut self, us: u32) {
        self.time += u64::from(us);
    }
}
fn main() {
    for (i, line) in io::stdin().lock().lines().enumerate() {
        let line = line.unwrap();
        let bytes: Vec<u8> = line
            .as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|h| u8::from_str_radix(std::str::from_utf8(h).unwrap(), 16).unwrap())
            .collect();
        let command = if i == 0 {
            boot::EXEC_GENERIC_BOOTLOADER
        } else {
            boot::EXEC_HS_BINARY
        };
        let event = boot::parse_event(
            GmcApiHeader {
                command,
                sequence: 0,
                param: 0,
                size: bytes.len() as u32,
            },
            &bytes,
            i == 0,
        )
        .unwrap();
        if let boot::Event::Generic(g) = event {
            println!("{} {} {}", g.descriptor.len(), g.ctx_dma, g.aperture);
        } else {
            let mut io = Io::default();
            boot::execute(&mut io, false, event, 0x1000, 0, &[], 0).unwrap();
            println!(
                "[{}]",
                io.writes
                    .iter()
                    .map(|(r, v)| format!("[{r},{v}]"))
                    .collect::<Vec<_>>()
                    .join(",")
            );
        }
    }
}
