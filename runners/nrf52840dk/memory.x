/* nRF52840 (PCA10056 / Solo 2) memory map.
 *
 *   0x0000_0000 .. 0x0000_1000  MBR
 *   0x0000_1000 .. 0x000A_4000  application (this firmware)
 *   0x000A_4000 .. 0x000F_4000  littlefs
 *   0x000F_4000 .. 0x0010_0000  Nordic Open Bootloader
 */
MEMORY
{
    FLASH      : ORIGIN = 0x00001000, LENGTH = 0x000A3000
    FILESYSTEM : ORIGIN = 0x000A4000, LENGTH = 0x00050000
    RAM        : ORIGIN = 0x20000000, LENGTH = 256K
}
