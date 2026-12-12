/* SPDX-License-Identifier: MIT */
#ifndef NV_RS_CHIPSET_INFO_H
#define NV_RS_CHIPSET_INFO_H
#include <linux/pci.h>

/* Read-only PCI enumeration shared by CPU queries and GSP system information.
 * The known platform match follows R620 nvcst.h and the bridge-class guard in
 * clFindFHBAndGetChipsetInfoIndex. Policy/flag encoding remains in Rust. */
struct nv_rs_chipset_facts {
    u64 host, chipset;
    u32 host_revision, chipset_revision;
};

static inline u64 nv_rs_chipset_pci_ids(const struct pci_dev *dev)
{
    return (u64)dev->device | ((u64)dev->vendor << 16) |
           ((u64)dev->subsystem_device << 32) | ((u64)dev->subsystem_vendor << 48);
}

static inline struct nv_rs_chipset_facts nv_rs_collect_chipset(void)
{
    struct nv_rs_chipset_facts out = { .host = U64_MAX, .chipset = U64_MAX };
    struct pci_dev *dev = pci_get_class(PCI_CLASS_BRIDGE_HOST << 8, NULL);
    if (dev) {
        out.host = nv_rs_chipset_pci_ids(dev);
        out.host_revision = dev->revision;
        out.chipset = out.host;
        out.chipset_revision = out.host_revision;
        pci_dev_put(dev);
    }
    dev = NULL;
    while ((dev = pci_get_device(PCI_VENDOR_ID_AMD, 0x790e, dev))) {
        if ((dev->class >> 16) != PCI_BASE_CLASS_BRIDGE)
            continue;
        out.chipset = nv_rs_chipset_pci_ids(dev);
        out.chipset_revision = dev->revision;
        pci_dev_put(dev);
        break;
    }
    return out;
}
#endif
