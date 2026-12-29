#!/usr/bin/env python3
"""Adds the Book2's touch panel and battery to the kernel's description of the tablet.

add-touch.py IN.dts OUT.dts   (IN from `dtc -I dtb -O dts`)

All of it is from the tablet's own ACPI table (device TSC1 and its power
sequence in PEP0): I2C bus IC12 (i2c@a8c000), address 0x20, HID descriptor 0x20,
interrupt GPIO 120 (level, low, no pull), reset GPIO 6 (low = held in reset). Order: reset
low, power on, 10 ms, reset high, 1.2 s.

Power is switched by a pin of the power chip (PM8998), 0x12 in ACPI. ACPI counts
those from 0 (the camera uses 0) and Linux from 1, so it is gpio19 here. gpio18
is the display's: a first try used it, and touch had no power.

The battery is a standard smart battery (device EMEC): bus I2C8, which is
i2c@89c000, address 0x0B, 100 kHz. The charger is at 0x09 there. It
waits to be told what to do, by Samsung's EmuEC driver on Windows: Linux has
nothing for it, so the level shows and the battery doesn't charge.
"""
import re, sys

s = open(sys.argv[1]).read()


def body(name):
    """Indent, start and end of the first node of that name."""
    m = re.search(r"\n([ \t]*)" + re.escape(name) + r" \{\n", s)
    if not m:
        sys.exit(f"no {name} in the device tree")
    return m.group(1), m.end(), s.index("\n" + m.group(1) + "};", m.end())


def own_phandle(name):
    ind, a, b = body(name)
    m = re.search(r"\n" + ind + r"\tphandle = <(0x[0-9a-f]+)>;", s[a - 1:b + 1])
    if not m:
        sys.exit(f"{name} has no phandle")
    return m.group(1)


def add(name, text):
    """Adds child nodes at the end of a node."""
    global s
    ind, _, b = body(name)
    s = s[:b] + "\n" + "".join("\n" + (ind + "\t" + l if l else "") for l in text.strip("\n").split("\n")) + s[b:]


tlmm = own_phandle("pinctrl@3400000")
_, a, b = body("gpio@c000")
if "qcom,pm8998-gpio" not in s[a:b]:
    sys.exit("the first gpio@c000 isn't the PM8998's")
pmic = own_phandle("gpio@c000")
_, a, b = body("i2c@a8c000")
if 'status = "okay"' not in s[a:b]:
    sys.exit("the touch panel's bus is off in this device tree")

ind, a, b = body("i2c@89c000")
s = s[:a] + s[a:b].replace('status = "disabled"', 'status = "okay"') + s[b:]
_, a, b = body("i2c@89c000")
if 'status = "okay"' not in s[a:b]:
    sys.exit("could not switch the battery's bus on")
add("i2c@89c000", """
clock-frequency = <100000>;
battery@b {
	compatible = "sbs,sbs-battery";
	reg = <0x0b>;
	sbs,i2c-retry-count = <3>;
	sbs,poll-retry-count = <10>;
};""")

add("pinctrl@3400000", """
touch_int: touch-int-state {
	pins = "gpio120";
	function = "gpio";
	bias-disable;
};
touch_rst: touch-rst-state {
	pins = "gpio6";
	function = "gpio";
	bias-disable;
	drive-strength = <2>;
};""")
add("gpio@c000", """
touch_en: touch-power-state {
	pins = "gpio19";
	function = "normal";
	power-source = <0>;
	bias-disable;
	qcom,drive-strength = <1>;
};""")
add("i2c@a8c000", f"""
touchscreen@20 {{
	compatible = "hid-over-i2c";
	reg = <0x20>;
	hid-descr-addr = <0x20>;
	interrupt-parent = <{tlmm}>;
	interrupts = <120 8>;
	reset-gpios = <{tlmm} 6 1>;
	vdd-supply = <&touch_vdd>;
	pinctrl-names = "default";
	pinctrl-0 = <&touch_int &touch_rst>;
	post-power-on-delay-ms = <20>;
	post-reset-deassert-delay-ms = <1200>;
}};""")
end = s.rindex("\n};")
s = s[:end] + f"""

	touch_vdd: regulator-touch-vdd {{
		compatible = "regulator-fixed";
		regulator-name = "touch_vdd";
		gpio = <{pmic} 19 0>;
		enable-active-high;
		pinctrl-names = "default";
		pinctrl-0 = <&touch_en>;
	}};""" + s[end:]
open(sys.argv[2], "w").write(s)
print(f"touch panel and battery added (pin controller {tlmm}, power chip pins {pmic})")
