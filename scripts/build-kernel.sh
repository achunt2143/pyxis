#!/bin/bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
BUILD_DIR="${PROJECT_ROOT}/target/kernel"
BOOT_DIR="${PROJECT_ROOT}/target/boot"
MODULES_INSTALL_DIR="${PROJECT_ROOT}/target/kernel-modules"

KERNEL_VERSION="${KERNEL_VERSION:-7.0.1}"
KERNEL_MAJOR="${KERNEL_MAJOR:-7}"
KERNEL_CONFIG="${KERNEL_CONFIG:-$SCRIPT_DIR/.config}"

RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m'

log_info() { echo -e "${BLUE}[INFO]${NC} $*"; }
log_success() { echo -e "${GREEN}[✓]${NC} $*"; }
log_error() { echo -e "${RED}[ERROR]${NC} $*" >&2; }
log_section() {
  echo ""
  echo "════════════════════════════════════════════"
  echo " $*"
  echo "════════════════════════════════════════════"
}

require_cmds() {
  for cmd in gcc make bc bison flex wget tar xz cpio perl; do
    command -v "$cmd" >/dev/null 2>&1 || { log_error "Missing command: $cmd"; exit 1; }
  done
  dpkg -s libelf-dev >/dev/null 2>&1 || { log_error "Missing package: libelf-dev"; exit 1; }
  dpkg -s libssl-dev >/dev/null 2>&1 || { log_error "Missing package: libssl-dev"; exit 1; }
}

force_kconfig() {
  local cfg="$1"

  ensure_y() {
    local sym="$1"
    if grep -q "^# ${sym} is not set" "$cfg"; then
      sed -i "s/^# ${sym} is not set/${sym}=y/" "$cfg"
    elif grep -q "^${sym}=m" "$cfg"; then
      sed -i "s/^${sym}=m/${sym}=y/" "$cfg"
    elif grep -q "^${sym}=n" "$cfg"; then
      sed -i "s/^${sym}=n/${sym}=y/" "$cfg"
    elif ! grep -q "^${sym}=" "$cfg"; then
      echo "${sym}=y" >> "$cfg"
    fi
  }

  # A driver for hardware not every machine has: a module, so udev loads it
  # (with its firmware) only where the device is.
  ensure_m() {
    local sym="$1"
    if grep -q "^${sym}=" "$cfg"; then
      sed -i "s/^${sym}=.*/${sym}=m/" "$cfg"
    elif grep -q "^# ${sym} is not set" "$cfg"; then
      sed -i "s/^# ${sym} is not set/${sym}=m/" "$cfg"
    else
      echo "${sym}=m" >> "$cfg"
    fi
  }

  ensure_n() {
    local sym="$1"
    if grep -q "^${sym}=" "$cfg"; then
      sed -i "s/^${sym}=.*/# ${sym} is not set/" "$cfg"
    elif ! grep -q "^# ${sym} is not set" "$cfg"; then
      echo "# ${sym} is not set" >> "$cfg"
    fi
  }

  # -----------------------------------------------------------------------
  # Block / storage
  # -----------------------------------------------------------------------
  ensure_y CONFIG_PCI
  ensure_y CONFIG_VIRTIO
  ensure_y CONFIG_VIRTIO_PCI
  ensure_y CONFIG_VIRTIO_BLK
  ensure_y CONFIG_VIRTIO_RING
  ensure_y CONFIG_SCSI
  ensure_y CONFIG_BLK_DEV_SD
  ensure_y CONFIG_ATA
  ensure_y CONFIG_SATA_AHCI
  ensure_y CONFIG_EXT4_FS
  ensure_y CONFIG_JBD2
  ensure_y CONFIG_MBCACHE

  # Alpha 7 install, update and recovery: the live ISO's optical drive and
  # file system, USB sticks, NVMe targets, and LUKS2 for the data partition
  # (cryptsetup needs the kernel's skcipher API for its keyslots).
  ensure_y CONFIG_BLK_DEV_SR
  ensure_y CONFIG_ISO9660_FS
  ensure_y CONFIG_JOLIET
  ensure_y CONFIG_USB_STORAGE
  ensure_y CONFIG_USB_UAS
  ensure_y CONFIG_BLK_DEV_NVME
  ensure_y CONFIG_DM_CRYPT
  ensure_y CONFIG_CRYPTO_XTS
  ensure_y CONFIG_CRYPTO_AES
  ensure_y CONFIG_CRYPTO_AES_NI_INTEL
  ensure_y CONFIG_CRYPTO_USER_API_SKCIPHER
  ensure_y CONFIG_CRYPTO_USER_API_HASH

  # -----------------------------------------------------------------------
  # Display / GPU
  # -----------------------------------------------------------------------
  # CONFIG_DRM_FBDEV_EMULATION is the one that actually controls console
  # resolution. CONFIG_FB + CONFIG_FRAMEBUFFER_CONSOLE alone give you fbcon,
  # but a KMS driver like virtio-gpu registers NO fbdev without the emulation
  # layer -- so fbcon stays bound to whatever early framebuffer the firmware
  # left behind (OVMF's 800x600 GOP) and the console never picks up the mode
  # QEMU advertises over EDID, even though Wayland/Evo on /dev/dri/card0 does.
  ensure_y CONFIG_DRM
  ensure_y CONFIG_DRM_VIRTIO_GPU
  ensure_y CONFIG_DRM_FBDEV_EMULATION
  ensure_y CONFIG_FB
  ensure_y CONFIG_FRAMEBUFFER_CONSOLE
  # simpledrm takes over the UEFI GOP framebuffer as a real DRM device, then
  # hands the aperture off to virtio-gpu when it probes. Without a DRM-based
  # early console the handoff is a plain efifb teardown, which is what leaves
  # the console stranded at the firmware mode.
  ensure_y CONFIG_SYSFB_SIMPLEFB
  ensure_y CONFIG_DRM_SIMPLEDRM
  # Bind fbcon to the primary (virtio-gpu) device rather than the first one
  # registered, which is the firmware framebuffer.
  ensure_y CONFIG_FRAMEBUFFER_CONSOLE_DETECT_PRIMARY

  # Alpha 8, one picture from power-on to the desktop. BGRT tells userspace
  # where the firmware's logo is. Deferred takeover keeps fbcon off the screen
  # until something writes to it, so a quiet boot leaves the firmware's picture
  # up instead of clearing it to a black console.
  # The machine's own clock. Without it every boot starts at the image's build
  # date and stays there until network time answers, which offline is never.
  ensure_y CONFIG_RTC_CLASS
  ensure_y CONFIG_RTC_HCTOSYS
  ensure_y CONFIG_RTC_SYSTOHC
  ensure_y CONFIG_RTC_INTF_SYSFS
  ensure_y CONFIG_RTC_INTF_PROC
  ensure_y CONFIG_RTC_INTF_DEV
  ensure_y CONFIG_RTC_DRV_CMOS
  ensure_y CONFIG_ACPI_BGRT
  ensure_y CONFIG_FRAMEBUFFER_CONSOLE_DEFERRED_TAKEOVER

  # Laptop and desktop GPUs. Modules: amdgpu and xe are large and need
  # firmware from the root file system (mkosi.conf.d/10-packages.conf), which
  # mkosi packs into the initrd with them. initrd-gpu loads the machine's
  # own before the splash starts; simpledrm draws it where there is none
  # (plymouth.use-simpledrm in mkosi.conf, or Plymouth waits DeviceTimeout).
  # MODULE_SIG_ALL signs them, which the forced lockdown below requires.
  ensure_y CONFIG_BACKLIGHT_CLASS_DEVICE
  ensure_y CONFIG_ACPI_VIDEO
  ensure_m CONFIG_DRM_I915
  ensure_m CONFIG_DRM_XE
  ensure_m CONFIG_DRM_AMDGPU
  # QEMU's plain display (-vga std). A module on purpose: like a laptop's GPU it
  # takes the screen from the firmware's framebuffer, so a VM can show what that
  # does to the splash.
  ensure_m CONFIG_DRM_BOCHS
  ensure_y CONFIG_DRM_AMD_DC
  # Sound over HDMI and DisplayPort comes with those GPUs.
  ensure_y CONFIG_SND_HDA_CODEC_HDMI

  # -----------------------------------------------------------------------
  # Serial console — QEMU's -serial mon:stdio exposes an ISA 16550-compatible
  # UART (ttyS0). Without the 8250 driver there's no /dev/ttyS0 node at all,
  # so `console=ttyS0,115200` on the kernel cmdline silently does nothing
  # and anything (busybox init respawn, getty) that opens /dev/ttyS0 fails
  # with "No such file or directory".
  # -----------------------------------------------------------------------
  ensure_y CONFIG_SERIAL_8250
  ensure_y CONFIG_SERIAL_8250_CONSOLE
  ensure_y CONFIG_SERIAL_CORE
  ensure_y CONFIG_SERIAL_CORE_CONSOLE
  # CONFIG_SERIAL_8250_NR_UARTS/RUNTIME_UARTS are integer-valued, not
  # bool -- leave them to olddefconfig's defaults (4 UARTs) below.

  # -----------------------------------------------------------------------
  # Input devices -- emulate.sh attaches virtio-keyboard-pci and a USB
  # usb-tablet (absolute pointer). Without these, none of them
  # produce a /dev/input/event* node, so libinput enumerates zero devices
  # (it initializes fine, it just never sees anything) and the compositor
  # renders but never receives motion/key events.
  # -----------------------------------------------------------------------
  ensure_y CONFIG_INPUT_EVDEV
  ensure_y CONFIG_INPUT_MOUSEDEV
  ensure_y CONFIG_INPUT_KEYBOARD
  ensure_y CONFIG_VIRTIO_INPUT
  ensure_y CONFIG_USB
  ensure_y CONFIG_HID
  ensure_y CONFIG_USB_HID
  ensure_y CONFIG_USB_XHCI_HCD
  ensure_y CONFIG_USB_EHCI_HCD
  ensure_y CONFIG_USB_UHCI_HCD
  ensure_y CONFIG_USB_OHCI_HCD

  # -----------------------------------------------------------------------
  # Device management
  # -----------------------------------------------------------------------
  ensure_y CONFIG_DEVTMPFS
  ensure_y CONFIG_DEVTMPFS_MOUNT
  ensure_y CONFIG_SYSFS
  ensure_y CONFIG_PROC_FS

  # -----------------------------------------------------------------------
  # Initramfs decompression — REQUIRED or the kernel panics with
  # "Initramfs unpacking failed: decompressor failed" at boot.
  # Must be =y (not =m) because modules are not yet loaded at unpack time.
  # -----------------------------------------------------------------------
  ensure_y CONFIG_BLK_DEV_INITRD
  ensure_y CONFIG_RD_GZIP
  ensure_y CONFIG_RD_ZSTD

  # -----------------------------------------------------------------------
  # Filesystem: tmpfs, overlay, squashfs, dm-verity
  # Without CONFIG_TMPFS the kernel rejects mount options such as mode=
  # with "Unknown parameter 'mode'" which causes systemd to fail mounting
  # /run, /dev/shm, and /tmp at startup. POSIX ACLs are needed by udev/logind.
  # -----------------------------------------------------------------------
  ensure_y CONFIG_TMPFS
  ensure_y CONFIG_TMPFS_XATTR
  ensure_y CONFIG_TMPFS_POSIX_ACL
  ensure_y CONFIG_OVERLAY_FS
  ensure_y CONFIG_SQUASHFS
  ensure_y CONFIG_SQUASHFS_XZ
  ensure_y CONFIG_SQUASHFS_ZSTD
  ensure_y CONFIG_BLK_DEV_LOOP
  ensure_y CONFIG_MD
  ensure_y CONFIG_BLK_DEV_DM
  ensure_y CONFIG_DM_VERITY

  # -----------------------------------------------------------------------
  # Filesystem: autofs
  # Renamed from autofs4 to autofs in Linux 5.7. systemd logs
  # "Failed to find module 'autofs4'" when this is absent.
  # -----------------------------------------------------------------------
  ensure_y CONFIG_AUTOFS_FS

  # -----------------------------------------------------------------------
  # Cgroups — required for systemd and container isolation.
  # CONFIG_CGROUP_BPF + CONFIG_MEMCG are needed for the cgroup2 mount
  # options nsdelegate and memory_recursiveprot that systemd requests.
  # Without them: "Failed to mount cgroup2 ... No such file or directory"
  # -----------------------------------------------------------------------
  ensure_y CONFIG_CGROUPS
  ensure_y CONFIG_CGROUP_BPF
  ensure_y CONFIG_MEMCG
  ensure_y CONFIG_CGROUP_WRITEBACK
  ensure_y CONFIG_CGROUP_SCHED
  ensure_y CONFIG_CGROUP_PIDS
  ensure_y CONFIG_CGROUP_FREEZER
  ensure_y CONFIG_CGROUP_DEVICE
  ensure_y CONFIG_CPUSETS

  # -----------------------------------------------------------------------
  # Syscall / IPC interfaces required by systemd, dbus, and udev
  # -----------------------------------------------------------------------
  ensure_y CONFIG_INOTIFY_USER
  ensure_y CONFIG_SIGNALFD
  ensure_y CONFIG_TIMERFD
  ensure_y CONFIG_EPOLL
  ensure_y CONFIG_UNIX       # AF_UNIX sockets (dbus, systemd socket activation)
  ensure_y CONFIG_NET        # base networking (AF_UNIX depends on this)

  # -----------------------------------------------------------------------
  # NIC driver — emulate.sh attaches `-device e1000,netdev=net0`. Found live
  # (booted the packaged image under QEMU): CONFIG_NET was enough for the
  # network *stack*, but with no matching NIC driver the e1000 PCI device
  # never gets a netdev at all -- `ip addr show` listed only lo/dummy0/sit0
  # (CONFIG_DUMMY's own always-there interface, plus the sit tunnel driver),
  # nothing hardware-backed for busybox udhcpc to request a lease on.
  # -----------------------------------------------------------------------
  ensure_y CONFIG_NET_VENDOR_INTEL
  ensure_y CONFIG_E1000
  ensure_y CONFIG_E1000E

  # -----------------------------------------------------------------------
  # Sound (alpha 5 item E). The config had `# CONFIG_SOUND is not set`, so
  # there was no ALSA at all and nothing in userspace could ever make a
  # sound. Two drivers, both built in:
  #   * HDA (intel-hda controller + the generic codec parser). This is what
  #     most real PCs have, and it is QEMU's `-device intel-hda
  #     -device hda-duplex`, which is what emulate.sh and the serial harness
  #     attach.
  #   * virtio-snd, QEMU's paravirtual sound card (`-device virtio-sound-pci`).
  # vela plays through PulseAudio only (its build defines MOZ_PULSEAUDIO, not
  # MOZ_ALSA), so userspace runs PipeWire with its Pulse server on top of these.
  # -----------------------------------------------------------------------
  ensure_y CONFIG_SOUND
  ensure_y CONFIG_SND
  ensure_y CONFIG_SND_TIMER
  ensure_y CONFIG_SND_PCM
  ensure_y CONFIG_SND_HWDEP
  ensure_y CONFIG_SND_PCI
  ensure_y CONFIG_SND_HDA_INTEL
  ensure_y CONFIG_SND_HDA_GENERIC
  ensure_y CONFIG_SND_HDA_CODEC_REALTEK
  ensure_y CONFIG_SND_VIRTIO

  # -----------------------------------------------------------------------
  # Unprivileged user namespaces: vela's content sandbox needs them, and
  # without them it runs genuinely degraded. Firefox's
  # sandbox-unprivileged-namespaces warning was telling the truth, and it is
  # only suppressed in app windows (nova.rs's user.js template) because a
  # notification bar there is noise. Batched into the same rebuild as sound.
  # -----------------------------------------------------------------------
  ensure_y CONFIG_NAMESPACES
  ensure_y CONFIG_USER_NS

  # -----------------------------------------------------------------------
  # Kernel hardening. These are hardening options matching Ubuntu's defaults.
  # SECURITY comes first: the lockdown, Landlock, Yama and dmesg options
  # depend on it, and olddefconfig would drop them otherwise.
  # CONFIG_LSM in .config already lists landlock, lockdown and yama.
  # No AppArmor: there are no profiles to load.
  # -----------------------------------------------------------------------
  ensure_y CONFIG_SECURITY
  ensure_y CONFIG_SECURITY_YAMA
  ensure_y CONFIG_SECURITY_LANDLOCK
  ensure_y CONFIG_SECURITY_LOCKDOWN_LSM
  ensure_y CONFIG_SECURITY_LOCKDOWN_LSM_EARLY
  ensure_y CONFIG_HARDENED_USERCOPY
  ensure_y CONFIG_FORTIFY_SOURCE
  ensure_y CONFIG_SLAB_FREELIST_HARDENED
  ensure_y CONFIG_SLAB_FREELIST_RANDOM
  ensure_y CONFIG_INIT_ON_ALLOC_DEFAULT_ON
  ensure_y CONFIG_IO_STRICT_DEVMEM
  ensure_y CONFIG_BPF_UNPRIV_DEFAULT_OFF
  ensure_y CONFIG_SECURITY_DMESG_RESTRICT
  # Lockdown does nothing unless told a mode, and nothing here writes a kernel
  # command line, so integrity mode is chosen at build time (no /dev/mem
  # writes, no unsigned kexec, no raw port access from root).
  ensure_n CONFIG_LOCK_DOWN_KERNEL_FORCE_NONE
  ensure_y CONFIG_LOCK_DOWN_KERNEL_FORCE_INTEGRITY
  # kexec would let a root process replace the running kernel without a
  # firmware reboot, so it is off.
  ensure_n CONFIG_KEXEC

  # -----------------------------------------------------------------------
  # Firewall: nftables with connection tracking, for a default-drop inbound
  # ruleset (/etc/nftables.conf, applied by rcS). NFT_LIMIT is the rate limit
  # on ping. NETFILTER_ADVANCED gates most of the rest.
  # -----------------------------------------------------------------------
  ensure_y CONFIG_NETFILTER
  ensure_y CONFIG_NETFILTER_ADVANCED
  ensure_y CONFIG_NF_CONNTRACK
  ensure_y CONFIG_NF_TABLES
  ensure_y CONFIG_NF_TABLES_INET
  ensure_y CONFIG_NF_TABLES_IPV4
  ensure_y CONFIG_NF_TABLES_IPV6
  ensure_y CONFIG_NFT_CT
  ensure_y CONFIG_NFT_LIMIT
  ensure_y CONFIG_NFT_REJECT
  ensure_y CONFIG_NFT_REJECT_INET
  ensure_y CONFIG_NF_REJECT_IPV4
  ensure_y CONFIG_NF_REJECT_IPV6
  ensure_y CONFIG_NFT_LOG
  # -----------------------------------------------------------------------
  # Real PCs. Everything above was found missing one VM boot at a time, and a
  # VM asks for little: until 2026-12-23 there was no MSI, x2APIC, interrupt
  # remapping or IOMMU here, and the first laptop (12th-gen Intel) froze on
  # the splash. This is what a distribution kernel turns on for a laptop,
  # from Ubuntu's 7.0 config. The platform is built in; devices are modules.
  # -----------------------------------------------------------------------
  local sym
  for sym in \
    PCI_MSI X86_X2APIC IOMMU_SUPPORT INTEL_IOMMU INTEL_IOMMU_DEFAULT_ON INTEL_IOMMU_SVM IRQ_REMAP AMD_IOMMU \
    PCIEPORTBUS PCIEAER PCIE_PME PCIE_PTM PCIEASPM PCI_ATS PCI_PRI PCI_PASID HOTPLUG_PCI HOTPLUG_PCI_PCIE HOTPLUG_PCI_ACPI \
    MICROCODE CPU_FREQ X86_INTEL_PSTATE X86_AMD_PSTATE X86_ACPI_CPUFREQ INTEL_IDLE SCHED_MC SCHED_MC_PRIO INTEL_TURBO_MAX_3 INTEL_HFI_THERMAL \
    ACPI_AC ACPI_BATTERY ACPI_BUTTON ACPI_FAN ACPI_THERMAL ACPI_DPTF ACPI_PLATFORM_PROFILE ACPI_WMI SUSPEND \
    PINCTRL GPIOLIB GPIO_ACPI PINCTRL_AMD PINCTRL_INTEL PINCTRL_TIGERLAKE PINCTRL_ALDERLAKE PINCTRL_ICELAKE PINCTRL_CANNONLAKE \
    PINCTRL_SUNRISEPOINT PINCTRL_JASPERLAKE PINCTRL_GEMINILAKE PINCTRL_METEORLAKE PINCTRL_METEORPOINT PINCTRL_INTEL_PLATFORM \
    X86_INTEL_LPSS X86_AMD_PLATFORM_DEVICE MFD_INTEL_LPSS_PCI MFD_INTEL_LPSS_ACPI DMADEVICES INTEL_IDMA64 PWM \
    I2C I2C_DESIGNWARE_CORE I2C_DESIGNWARE_PLATFORM I2C_DESIGNWARE_PCI I2C_HID I2C_HID_ACPI HID_MULTITOUCH \
    USB_ROLE_SWITCH TYPEC INTEL_SCU_PLATFORM INTEL_SCU_PCI USB_XHCI_PCI VMD \
    RFKILL WLAN LEDS_CLASS NEW_LEDS WATCHDOG SOFTLOCKUP_DETECTOR EFI_PARTITION VFAT_FS PSTORE EFI_VARS_PSTORE \
    HIDRAW LEDS_CLASS_MULTICOLOR X86_PLATFORM_DRIVERS_DELL X86_PLATFORM_DRIVERS_HP USB_NET_DRIVERS MEDIA_SUPPORT MEDIA_CAMERA_SUPPORT MEDIA_USB_SUPPORT; do
    ensure_y "CONFIG_$sym"
  done
  for sym in \
    I2C_I801 I2C_PIIX4 TYPEC_UCSI UCSI_ACPI TYPEC_TCPM TYPEC_DP_ALTMODE TYPEC_TBT_ALTMODE TYPEC_MUX_INTEL_PMC USB4 \
    INTEL_MEI INTEL_MEI_ME INTEL_MEI_HDCP INTEL_MEI_PXP INTEL_PMT_TELEMETRY INTEL_PMC_CORE INTEL_VSEC INT340X_THERMAL INTEL_RAPL INTEL_POWERCLAMP \
    INTEL_HID_EVENT INTEL_VBTN INTEL_ISH_HID IIO HID_SENSOR_HUB HID_SENSOR_IIO_COMMON HID_SENSOR_ACCEL_3D HID_SENSOR_GYRO_3D HID_SENSOR_ALS \
    HID_SENSOR_DEVICE_ROTATION HID_SENSOR_CUSTOM_INTEL_HINGE HID_WACOM HID_LOGITECH HID_LOGITECH_DJ HID_LOGITECH_HIDPP HID_APPLE HID_MAGICMOUSE \
    SAMSUNG_GALAXYBOOK SAMSUNG_LAPTOP THINKPAD_ACPI IDEAPAD_LAPTOP DELL_LAPTOP DELL_WMI HP_WMI ASUS_WMI ASUS_NB_WMI ACER_WMI LG_LAPTOP HUAWEI_WMI \
    CFG80211 MAC80211 MAC80211_HWSIM IWLWIFI IWLMVM IWLMLD ATH9K ATH10K ATH10K_PCI ATH11K ATH11K_PCI ATH12K RTW88 RTW88_8822CE RTW88_8821CE \
    RTW89 RTW89_8851BE RTW89_8852AE RTW89_8852BE RTW89_8852CE RTW89_8922AE MT7921E MT7925E BRCMFMAC \
    BT BT_RFCOMM BT_BNEP BT_HIDP BT_HCIBTUSB UHID \
    R8169 IGC IGB AQTION USB_USBNET USB_RTL8152 USB_NET_AX88179_178A USB_NET_CDCETHER USB_NET_CDC_NCM USB_NET_RNDIS_HOST USB_IPHETH \
    MMC MMC_BLOCK MMC_SDHCI MMC_SDHCI_PCI MMC_SDHCI_ACPI MISC_RTSX_PCI MMC_REALTEK_PCI SCSI_UFSHCD SCSI_UFSHCD_PCI EXFAT_FS NTFS3_FS \
    USB_VIDEO_CLASS SND_USB_AUDIO SND_HDA_CODEC_CONEXANT SND_HDA_CODEC_ANALOG SND_HDA_CODEC_CIRRUS SND_HDA_CODEC_SIGMATEL SND_HDA_CODEC_VIA; do
    ensure_m "CONFIG_$sym"
  done
  for sym in BT_BREDR BT_LE BT_HCIBTUSB_AUTOSUSPEND BT_HCIBTUSB_BCM BT_HCIBTUSB_MTK BT_HCIBTUSB_RTL BRCMFMAC_PCIE; do
    ensure_y "CONFIG_$sym"
  done
  # Not here: Intel's sound DSP (SND_SOC_SOF). With the driver but without its
  # firmware package a laptop has no sound at all; without the driver the
  # speakers work the plain HDA way and only the built-in microphones don't.
}

main() {
  log_section "Pyxis Kernel Build"
  log_info "Target kernel: ${KERNEL_VERSION}"
  log_info "Config file: ${KERNEL_CONFIG}"

  require_cmds
  [[ -f "$KERNEL_CONFIG" ]] || { log_error "Config not found: $KERNEL_CONFIG"; exit 1; }

  mkdir -p "$BUILD_DIR" "$BOOT_DIR"
  cd "$BUILD_DIR"

  local archive="linux-${KERNEL_VERSION}.tar.xz"
  local url="https://cdn.kernel.org/pub/linux/kernel/v${KERNEL_MAJOR}.x/${archive}"

  if [[ ! -f "$archive" ]]; then
    log_info "Downloading ${archive}"
    wget -O "$archive" "$url"
  fi

  if [[ ! -d "linux-${KERNEL_VERSION}" ]]; then
    log_info "Extracting source"
    tar -xf "$archive"
  fi

  cd "linux-${KERNEL_VERSION}"

  log_info "Applying config"
  cp "$KERNEL_CONFIG" .config
  force_kconfig .config
  make olddefconfig

  # olddefconfig drops a symbol whose dependencies are missing without a word,
  # which is how the image shipped with no laptop GPU driver until alpha 8.
  local want
  for want in CONFIG_ACPI_BGRT=y CONFIG_FRAMEBUFFER_CONSOLE_DEFERRED_TAKEOVER=y \
              CONFIG_DRM_I915=m CONFIG_DRM_XE=m CONFIG_DRM_AMDGPU=m CONFIG_DRM_BOCHS=m \
              CONFIG_DRM_AMD_DC=y CONFIG_MODULE_SIG_ALL=y \
              CONFIG_PCI_MSI=y CONFIG_X86_X2APIC=y CONFIG_IRQ_REMAP=y CONFIG_INTEL_IOMMU=y \
              CONFIG_AMD_IOMMU=y CONFIG_PINCTRL_ALDERLAKE=y CONFIG_I2C_HID_ACPI=y \
              CONFIG_HID_MULTITOUCH=y CONFIG_MFD_INTEL_LPSS_PCI=y CONFIG_IWLWIFI=m \
              CONFIG_IWLMVM=m CONFIG_BT_HCIBTUSB=m CONFIG_UCSI_ACPI=m \
              CONFIG_EFI_VARS_PSTORE=y CONFIG_SAMSUNG_GALAXYBOOK=m; do
    grep -q "^${want}$" .config || { log_error "kernel config lost ${want}"; exit 1; }
  done

  log_info "Building kernel and modules"
  make -j"$(nproc)" bzImage modules

  log_info "Installing kernel modules to ${MODULES_INSTALL_DIR}"
  rm -rf "$MODULES_INSTALL_DIR"
  mkdir -p "$MODULES_INSTALL_DIR"
  make INSTALL_MOD_PATH="$MODULES_INSTALL_DIR" modules_install

  local kernel_image="arch/x86/boot/bzImage"
  [[ -f "$kernel_image" ]] || { log_error "Kernel image not found"; exit 1; }

  cp "$kernel_image" "${BOOT_DIR}/vmlinuz-pyxis"
  [[ -f System.map ]] && cp System.map "${BOOT_DIR}/System.map-pyxis"

  log_success "Kernel built: ${BOOT_DIR}/vmlinuz-pyxis"
  log_success "Kernel modules installed under: ${MODULES_INSTALL_DIR}/lib/modules/$(make -s kernelrelease)"
  log_info "Kernel release: $(make -s kernelrelease)"
}

main "$@"
