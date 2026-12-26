/// Snapshot entries must come from devices actually owned by this driver.
/// Product metadata or another driver's sysfs devices are not live inventory.
use nv_rs_abi::{CardInfo, Wire};
pub const EINVAL: i32 = -22;

pub struct InventoryCard {
    pub excluded: bool,
    pub info: nv_rs_abi::CardInfo,
}
pub trait CardInventory {
    fn registered_count(&self) -> usize;
    fn card(&self, index: usize) -> Option<InventoryCard>;
}
pub struct EmptyInventory;
impl CardInventory for EmptyInventory {
    fn registered_count(&self) -> usize {
        0
    }
    fn card(&self, _: usize) -> Option<InventoryCard> {
        None
    }
}
/// Exact nv.c nvidia_read_card_info behavior: zero whole entries before the
/// capacity check, preserve any trailing incomplete entry, count excluded GPUs
/// for required capacity but omit them from returned valid entries.
pub fn card_info<I: CardInventory>(bytes: &mut [u8], inventory: &I) -> i32 {
    let capacity = bytes.len() / CardInfo::SIZE;
    crate::le::idx::zero(&mut bytes[..capacity * CardInfo::SIZE]);
    let registered = inventory.registered_count();
    if capacity < registered {
        return EINVAL;
    }
    let mut output = 0;
    for i in 0..registered {
        let Some(mut card) = inventory.card(i) else {
            return EINVAL;
        };
        if card.excluded {
            continue;
        }
        card.info.valid = 1;
        // Original memset + assignments leave these fields zero.
        card.info.pci_info.function = 0;
        card.info.dev_name = [0; 10];
        if card
            .info
            .encode(&mut bytes[output * CardInfo::SIZE..(output + 1) * CardInfo::SIZE])
            .is_err()
        {
            return EINVAL;
        }
        output += 1;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Cards;
    impl CardInventory for Cards {
        fn registered_count(&self) -> usize {
            2
        }
        fn card(&self, index: usize) -> Option<InventoryCard> {
            if index >= 2 {
                return None;
            }
            Some(InventoryCard {
                excluded: index == 1,
                info: CardInfo {
                    valid: 0,
                    pci_info: nv_rs_abi::PciInfo {
                        domain: 7,
                        bus: 26,
                        slot: 0,
                        function: 3,
                        vendor_id: 0x10de,
                        device_id: 0x1db5,
                    },
                    gpu_id: 99,
                    interrupt_line: 10,
                    reg_address: 0x100000,
                    reg_size: 0x10000,
                    fb_address: 0x200000,
                    fb_size: 0x100000,
                    minor_number: 4,
                    dev_name: [0xff; 10],
                },
            })
        }
    }
    #[test]
    fn excluded_counts_for_capacity_and_zero_before_failure() {
        let mut b = [0xa5; 72];
        assert_eq!(card_info(&mut b, &Cards), EINVAL);
        assert_eq!(b, [0; 72]);
    }
    #[test]
    fn complete_entries_tail_and_unassigned_fields() {
        let mut b = [0xa5; 147];
        assert_eq!(card_info(&mut b, &Cards), 0);
        let card = CardInfo::decode(&b[..72]).unwrap();
        assert_eq!(card.valid, 1);
        assert_eq!(card.gpu_id, 99);
        assert_eq!(card.pci_info.function, 0);
        assert_eq!(card.dev_name, [0; 10]);
        assert_eq!(&b[72..144], &[0; 72]);
        assert_eq!(&b[144..], &[0xa5; 3]);
    }
    #[test]
    fn empty_driver_is_not_the_product_matrix() {
        let mut b = [0xa5; 73];
        assert_eq!(card_info(&mut b, &EmptyInventory), 0);
        assert_eq!(&b[..72], &[0; 72]);
        assert_eq!(b[72], 0xa5);
        assert_eq!(EmptyInventory.registered_count(), 0);
    }
}
