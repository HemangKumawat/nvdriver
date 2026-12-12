/* Actual read-only collector under a reference-counted PCI enumeration model. */
#include <assert.h>
#include <stdio.h>
#include <string.h>
#include "chipset_info.h"
static struct pci_dev devices[8];
static unsigned count;
static struct pci_dev *next(unsigned vendor, unsigned device, unsigned class, struct pci_dev *from)
{
    unsigned start = from ? (unsigned)(from - devices + 1) : 0;
    if (from) pci_dev_put(from);
    for (unsigned i = start; i < count; ++i) {
        struct pci_dev *d = &devices[i];
        if ((class && d->class == class) || (!class && d->vendor == vendor && d->device == device)) {
            ++d->refs;
            return d;
        }
    }
    return NULL;
}
struct pci_dev *pci_get_class(unsigned class, struct pci_dev *from) { return next(0, 0, class, from); }
struct pci_dev *pci_get_device(unsigned vendor, unsigned device, struct pci_dev *from) { return next(vendor, device, 0, from); }
void pci_dev_put(struct pci_dev *d) { assert(d->refs == 1); --d->refs; }
static struct nv_rs_chipset_facts collect(void)
{
    struct nv_rs_chipset_facts facts = nv_rs_collect_chipset();
    for (unsigned i = 0; i < count; ++i) assert(devices[i].refs == 0);
    return facts;
}
int main(void)
{
    struct nv_rs_chipset_facts f = collect();
    assert(f.host == U64_MAX && f.chipset == U64_MAX);
    devices[0] = (struct pci_dev){.vendor=0x1022,.device=0x1450,.class=0x060000,.subsystem_vendor=0x1043,.subsystem_device=0x8761,.revision=2};
    count = 1; f = collect();
    assert(f.host == 0x1043876110221450ULL && f.chipset == f.host);
    assert(f.host_revision == 2 && f.chipset_revision == 2);
    devices[1] = (struct pci_dev){.vendor=0x1022,.device=0x790e,.class=0x030000,.revision=9};
    count = 2; f = collect(); assert(f.chipset == f.host);
    devices[2] = (struct pci_dev){.vendor=0x1022,.device=0x790e,.class=0x060100,.subsystem_vendor=0x1043,.subsystem_device=0x8761,.revision=3};
    count = 3; f = collect();
    assert(f.chipset == 0x104387611022790eULL && f.host == 0x1043876110221450ULL);
    assert(f.host_revision == 2 && f.chipset_revision == 3);
    devices[0].class = 0x030000; f = collect();
    assert(f.host == U64_MAX && f.chipset == 0x104387611022790eULL);
    devices[2].vendor = 0x8086; f = collect(); assert(f.host == U64_MAX && f.chipset == U64_MAX);
    puts("six actual collector cases passed; all PCI references released");
}
