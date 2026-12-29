// SPDX-License-Identifier: GPL-2.0-only
/*
 * The ISL9238 driver against a pretend charger and the real sbs-battery driver
 * against a pretend battery. The charger here keeps the real one's rules: it
 * takes the battery off when nobody writes to it in time, it charges by itself
 * if allowed to, and it notes every write.
 */
#include <kunit/test.h>
#include <linux/delay.h>
#include <linux/i2c.h>
#include <linux/platform_device.h>
#include <linux/power_supply.h>
#include <linux/property.h>

struct chg_write { u8 reg; u16 val; };

struct bench {
	struct i2c_adapter adap;
	struct i2c_client *charger, *battery;
	spinlock_t lock;
	u16 c[256], b[256];
	bool adapter, broken, bat_broken;
	unsigned long last_write;
	int writes, over_current, over_voltage, longest_gap_ms, bat_mode_writes;
	struct chg_write log[64];
};

static u32 timeout_ms(struct bench *k)
{
	static const u32 t[] = { 175000, 87500, 43750, 5000 };

	return t[(k->c[0x4c] >> 11) & 3];
}

/* What the chip would do right now */
static bool charging(struct bench *k)
{
	if (!k->adapter || (k->c[0x4d] & BIT(12)))
		return false;
	if (!(k->c[0x4c] & BIT(7)))
		return true;	/* on its own, at 2 A, whatever the battery says */
	if (!(k->c[0x39] & BIT(7)) &&
	    time_after(jiffies, k->last_write + msecs_to_jiffies(timeout_ms(k))))
		return false;
	return k->c[0x14] != 0;
}

static s32 bench_xfer(struct i2c_adapter *adap, u16 addr, unsigned short flags,
		      char rw, u8 reg, int size, union i2c_smbus_data *d)
{
	struct bench *k = i2c_get_adapdata(adap);

	if (size != I2C_SMBUS_WORD_DATA)
		return size == I2C_SMBUS_QUICK ? 0 : -EOPNOTSUPP;
	usleep_range(200, 400);		/* it may sleep, as the real one does */
	guard(spinlock)(&k->lock);

	if (addr == 0x0b) {
		if (k->bat_broken)
			return -ENXIO;
		if (rw == I2C_SMBUS_READ) {
			d->word = k->b[reg];
		} else {
			k->b[reg] = d->word;
			k->bat_mode_writes++;
		}
		return 0;
	}
	if (addr != 0x09 || k->broken)
		return -ENXIO;

	if (rw == I2C_SMBUS_READ) {
		if (reg == 0x4d) {
			u16 v = k->c[0x4d] & BIT(12);

			if (k->adapter)
				v |= BIT(14) | (charging(k) ? 5 : 4) << 8;
			else
				v |= 14 << 8;
			d->word = v;
		} else {
			d->word = k->c[reg];
		}
		return 0;
	}

	if (k->writes < ARRAY_SIZE(k->log))
		k->log[k->writes] = (struct chg_write){ reg, d->word };
	k->writes++;
	if (reg == 0x14 || reg == 0x15) {
		int gap = jiffies_to_msecs(jiffies - k->last_write);

		k->longest_gap_ms = max(k->longest_gap_ms, gap);
		k->last_write = jiffies;
	}
	if (reg == 0x14 && d->word > 3000)
		k->over_current++;
	if (reg == 0x15 && d->word > 8696)
		k->over_voltage++;
	if (reg == 0x14)
		d->word = min_t(u16, d->word & 0x1ffc, 6080);
	if (reg == 0x15) {
		if (!d->word)
			return 0;
		d->word &= 0x7ff8;
	}
	k->c[reg] = d->word;
	return 0;
}

static u32 bench_func(struct i2c_adapter *adap)
{
	return I2C_FUNC_SMBUS_WORD_DATA | I2C_FUNC_SMBUS_QUICK;
}

static const struct i2c_algorithm bench_algo = {
	.smbus_xfer = bench_xfer, .functionality = bench_func,
};

static const struct property_entry cell_props[] = {
	PROPERTY_ENTRY_STRING("compatible", "simple-battery"),
	PROPERTY_ENTRY_U32("constant-charge-current-max-microamp", 3000000),
	PROPERTY_ENTRY_U32("constant-charge-voltage-max-microvolt", 8696000),
	PROPERTY_ENTRY_U32_ARRAY("operating-range-celsius", ((const u32[]){ 0, 45 })),
	{ }
};
static const struct software_node cell_node = { .name = "t-cell", .properties = cell_props };
static const struct property_entry chg_props[] = {
	PROPERTY_ENTRY_REF("monitored-battery", &cell_node), { }
};
static const struct software_node chg_node = { .name = "t-charger", .properties = chg_props };
static const struct property_entry bat_props[] = {
	PROPERTY_ENTRY_REF("power-supplies", &chg_node),
	PROPERTY_ENTRY_BOOL("sbs,disable-charger-broadcasts"),
	{ }
};
static const struct software_node bat_node = { .name = "t-battery", .properties = bat_props };
static const struct software_node nolimit_node = { .name = "t-nolimit" };
static const struct software_node *nodes[] = {
	&cell_node, &chg_node, &bat_node, &nolimit_node, NULL
};

/* As read on the tablet, plugged in from the start, at 84% */
static void tablet(struct bench *k)
{
	k->c[0x14] = 0x0bb8; k->c[0x15] = 0x21f8; k->c[0x39] = 0x0018;
	k->c[0x3c] = 0x0008; k->c[0x3d] = 0x2b80; k->c[0x3e] = 0x1800;
	k->c[0x3f] = k->c[0x3b] = 0x04e0; k->c[0x4c] = 0x0880;
	k->c[0xfe] = 0x0049; k->c[0xff] = 0x000c;
	k->b[0x14] = 1224; k->b[0x15] = 8800; k->b[0x08] = 2982;	/* 25.05 C */
	k->b[0x09] = 8180; k->b[0x0d] = 84; k->b[0x16] = 0x00c0;
	k->b[0x03] = 0x0000;
	k->adapter = true;
	k->last_write = jiffies;
}

static int bench_init(struct kunit *t)
{
	struct bench *k = kunit_kzalloc(t, sizeof(*k), GFP_KERNEL);

	KUNIT_ASSERT_NOT_NULL(t, k);
	t->priv = k;
	spin_lock_init(&k->lock);
	tablet(k);
	KUNIT_ASSERT_EQ(t, software_node_register_node_group(nodes), 0);
	k->adap.owner = THIS_MODULE;
	k->adap.algo = &bench_algo;
	strscpy(k->adap.name, "bench", sizeof(k->adap.name));
	i2c_set_adapdata(&k->adap, k);
	KUNIT_ASSERT_EQ(t, i2c_add_adapter(&k->adap), 0);
	return 0;
}

static void bench_exit(struct kunit *t)
{
	struct bench *k = t->priv;

	if (k->battery)
		i2c_unregister_device(k->battery);
	if (k->charger)
		i2c_unregister_device(k->charger);
	i2c_del_adapter(&k->adap);
	software_node_unregister_node_group(nodes);
}

static struct i2c_client *add(struct bench *k, const char *type, u8 addr,
			      const struct software_node *node)
{
	struct i2c_board_info info = { .addr = addr, .swnode = node };

	strscpy(info.type, type, sizeof(info.type));
	return i2c_new_client_device(&k->adap, &info);
}

static void start(struct kunit *t)
{
	struct bench *k = t->priv;

	k->charger = add(k, "isl9238", 0x09, &chg_node);
	KUNIT_ASSERT_FALSE(t, IS_ERR(k->charger));
	KUNIT_ASSERT_NOT_NULL_MSG(t, k->charger->dev.driver, "charger driver did not start");
	k->battery = add(k, "sbs-battery", 0x0b, &bat_node);
	KUNIT_ASSERT_FALSE(t, IS_ERR(k->battery));
	KUNIT_ASSERT_NOT_NULL_MSG(t, k->battery->dev.driver, "battery driver did not start");
	msleep(12000);
	k->longest_gap_ms = 0;
}

static int prop(enum power_supply_property p)
{
	struct power_supply *psy = power_supply_get_by_name("isl9238-charger");
	union power_supply_propval v = { .intval = -1 };
	int ret = psy ? power_supply_get_property(psy, p, &v) : -ENODEV;

	if (psy)
		power_supply_put(psy);
	return ret ?: v.intval;
}

static int current_writes(struct bench *k, int from)
{
	int i, n = 0;

	for (i = from; i < min_t(int, k->writes, ARRAY_SIZE(k->log)); i++)
		n += k->log[i].reg == 0x14 || k->log[i].reg == 0x15;
	return n;
}

static void t_charges(struct kunit *t)
{
	struct bench *k = t->priv;

	start(t);
	KUNIT_EXPECT_EQ(t, k->c[0x14], 1224);
	KUNIT_EXPECT_EQ(t, k->c[0x15], 8696);	/* it asked for 8800 */
	KUNIT_EXPECT_TRUE(t, charging(k));
	KUNIT_EXPECT_EQ(t, prop(POWER_SUPPLY_PROP_ONLINE), 1);
	KUNIT_EXPECT_EQ(t, prop(POWER_SUPPLY_PROP_STATUS), POWER_SUPPLY_STATUS_CHARGING);
	KUNIT_EXPECT_EQ(t, prop(POWER_SUPPLY_PROP_CONSTANT_CHARGE_CURRENT), 1224000);
	KUNIT_EXPECT_EQ(t, prop(POWER_SUPPLY_PROP_CONSTANT_CHARGE_VOLTAGE), 8696000);
	KUNIT_EXPECT_EQ(t, k->c[0x3f], 0x04e0);	/* the adapter's limit is not ours */
	KUNIT_EXPECT_EQ(t, k->c[0x3e], 0x1800);
}

static void t_keeps_charging(struct kunit *t)
{
	struct bench *k = t->priv;
	int i;

	start(t);
	for (i = 0; i < 3 * 60; i++) {		/* three hours */
		msleep(60000);
		KUNIT_ASSERT_TRUE(t, charging(k));
	}
	KUNIT_EXPECT_LT(t, k->longest_gap_ms, 87500 / 2);
	KUNIT_EXPECT_EQ(t, k->over_current, 0);
	KUNIT_EXPECT_EQ(t, k->over_voltage, 0);
}

static void t_limits(struct kunit *t)
{
	struct bench *k = t->priv;

	k->b[0x14] = 0xffff; k->b[0x15] = 0xffff;	/* "as much as you have" */
	start(t);
	KUNIT_EXPECT_EQ(t, k->c[0x14], 3000);
	KUNIT_EXPECT_EQ(t, k->c[0x15], 8696);
	KUNIT_EXPECT_EQ(t, k->over_current, 0);
	KUNIT_EXPECT_EQ(t, k->over_voltage, 0);
	k->b[0x15] = 5000;	/* less than the tablet itself needs */
	msleep(12000);
	KUNIT_EXPECT_EQ(t, k->c[0x14], 0);
	KUNIT_EXPECT_EQ(t, k->c[0x15], 8696);
}

static void t_full(struct kunit *t)
{
	struct bench *k = t->priv;
	int n;

	k->b[0x14] = 0; k->b[0x15] = 0;		/* as at 86% */
	start(t);
	KUNIT_EXPECT_EQ(t, k->c[0x14], 0);
	KUNIT_EXPECT_FALSE(t, charging(k));
	KUNIT_EXPECT_EQ(t, prop(POWER_SUPPLY_PROP_STATUS), POWER_SUPPLY_STATUS_NOT_CHARGING);
	n = k->writes;
	msleep(3600000);
	KUNIT_EXPECT_EQ(t, k->writes, n);	/* and then leaves it alone */
	KUNIT_EXPECT_EQ(t, k->c[0x15], 0x21f8);
	k->b[0x14] = 1224; k->b[0x15] = 8800;
	msleep(12000);
	KUNIT_EXPECT_TRUE(t, charging(k));
	k->b[0x14] = 0;
	msleep(12000);
	KUNIT_EXPECT_FALSE(t, charging(k));
}

static void t_temperature(struct kunit *t)
{
	/* tenths of a kelvin (sbs-battery takes 2731 for 0 C) -> may it charge? */
	static const struct { u16 t; bool ok; } v[] = {
		{ 2982, true }, { 2730, false }, { 2731, true }, { 2631, false },
		{ 3181, true }, { 3182, false }, { 3331, false }, { 2982, true },
	};
	struct bench *k = t->priv;
	int i;

	start(t);
	for (i = 0; i < ARRAY_SIZE(v); i++) {
		k->b[0x08] = v[i].t;
		msleep(12000);
		KUNIT_EXPECT_EQ_MSG(t, charging(k), v[i].ok, "at %d", v[i].t);
	}
}

static void t_unplug(struct kunit *t)
{
	struct bench *k = t->priv;
	int n;

	/* As read on the tablet, on its battery */
	k->adapter = false;
	k->c[0x14] = 0; k->c[0x4c] = 0x0800;
	start(t);
	KUNIT_EXPECT_EQ(t, prop(POWER_SUPPLY_PROP_ONLINE), 0);
	KUNIT_EXPECT_EQ(t, prop(POWER_SUPPLY_PROP_STATUS), POWER_SUPPLY_STATUS_NOT_CHARGING);
	KUNIT_EXPECT_EQ(t, current_writes(k, 0), 0);
	KUNIT_EXPECT_TRUE(t, k->c[0x4c] & BIT(7));	/* never on its own */
	n = k->writes;
	msleep(600000);
	KUNIT_EXPECT_EQ(t, k->writes, n);
	k->adapter = true;
	msleep(12000);
	KUNIT_EXPECT_TRUE(t, charging(k));
	KUNIT_EXPECT_EQ(t, k->c[0x14], 1224);
	k->adapter = false;
	msleep(12000);
	KUNIT_EXPECT_EQ(t, k->c[0x14], 0);
	KUNIT_EXPECT_EQ(t, prop(POWER_SUPPLY_PROP_ONLINE), 0);
}

static void t_battery_gone(struct kunit *t)
{
	struct bench *k = t->priv;

	start(t);
	k->bat_broken = true;			/* it stops answering */
	msleep(12000);
	KUNIT_EXPECT_FALSE(t, charging(k));
	KUNIT_EXPECT_EQ(t, k->c[0x14], 0);
	k->bat_broken = false;
	msleep(12000);
	KUNIT_EXPECT_TRUE(t, charging(k));
	k->c[0x4d] |= BIT(12);			/* it is taken out */
	msleep(12000);
	KUNIT_EXPECT_EQ(t, k->c[0x14], 0);
}

static void t_no_battery_driver(struct kunit *t)
{
	struct bench *k = t->priv;

	k->charger = add(k, "isl9238", 0x09, &chg_node);
	KUNIT_ASSERT_FALSE(t, IS_ERR(k->charger));
	KUNIT_ASSERT_NOT_NULL(t, k->charger->dev.driver);
	msleep(60000);
	KUNIT_EXPECT_EQ(t, k->c[0x14], 0);
	KUNIT_EXPECT_FALSE(t, charging(k));
}

static void t_bus_error(struct kunit *t)
{
	struct bench *k = t->priv;

	start(t);
	k->broken = true;
	msleep(120000);
	KUNIT_EXPECT_FALSE(t, charging(k));	/* the chip's own timeout */
	KUNIT_EXPECT_LT(t, prop(POWER_SUPPLY_PROP_ONLINE), 0);
	k->broken = false;
	msleep(12000);
	KUNIT_EXPECT_TRUE(t, charging(k));
}

static void t_short_timeout(struct kunit *t)
{
	struct bench *k = t->priv;
	int i;

	k->c[0x4c] = 0x1800;			/* 5 s, and on its own */
	k->c[0x39] = 0x0098;			/* timeout off */
	start(t);
	KUNIT_EXPECT_FALSE(t, k->c[0x39] & BIT(7));
	for (i = 0; i < 600; i++) {
		msleep(100);
		KUNIT_ASSERT_TRUE(t, charging(k));
	}
	KUNIT_EXPECT_LT(t, k->longest_gap_ms, 2500);
}

static void t_given_back(struct kunit *t)
{
	struct bench *k = t->priv;
	struct device *dev;
	int n;

	k->c[0x4c] = 0x0800; k->c[0x39] = 0x0098;
	start(t);
	KUNIT_EXPECT_EQ(t, k->c[0x4c], 0x0880);
	KUNIT_EXPECT_EQ(t, k->c[0x39], 0x0018);
	dev = &k->charger->dev;
	to_i2c_driver(dev->driver)->shutdown(k->charger);
	KUNIT_EXPECT_EQ(t, k->c[0x14], 0);
	KUNIT_EXPECT_EQ(t, k->c[0x4c], 0x0800);
	KUNIT_EXPECT_EQ(t, k->c[0x39], 0x0098);
	n = k->writes;
	msleep(60000);
	KUNIT_EXPECT_EQ(t, k->writes, n);	/* nothing after a shutdown */
}

static void t_unbind(struct kunit *t)
{
	struct bench *k = t->priv;

	start(t);
	i2c_unregister_device(k->battery);
	k->battery = NULL;
	msleep(12000);
	KUNIT_EXPECT_FALSE(t, charging(k));
	i2c_unregister_device(k->charger);
	k->charger = NULL;
	KUNIT_EXPECT_EQ(t, k->c[0x14], 0);
	KUNIT_EXPECT_EQ(t, k->c[0x4c], 0x0880);
}

static void t_refuses(struct kunit *t)
{
	struct bench *k = t->priv;
	struct i2c_client *c;

	k->c[0xff] = 0x000e;			/* another chip */
	c = add(k, "isl9238", 0x09, &chg_node);
	KUNIT_ASSERT_FALSE(t, IS_ERR(c));
	KUNIT_EXPECT_NULL(t, c->dev.driver);
	i2c_unregister_device(c);
	k->c[0xff] = 0x000c;			/* no limits known */
	c = add(k, "isl9238", 0x09, &nolimit_node);
	KUNIT_ASSERT_FALSE(t, IS_ERR(c));
	KUNIT_EXPECT_NULL(t, c->dev.driver);
	i2c_unregister_device(c);
	KUNIT_EXPECT_EQ(t, k->writes, 0);
}

static void t_broadcasts(struct kunit *t)
{
	struct bench *k = t->priv;

	start(t);	/* the battery must not talk to the charger past us */
	KUNIT_EXPECT_TRUE(t, k->b[0x03] & BIT(14));
}

static struct kunit_case cases[] = {
	KUNIT_CASE(t_charges), KUNIT_CASE(t_keeps_charging), KUNIT_CASE(t_limits),
	KUNIT_CASE(t_full), KUNIT_CASE(t_temperature), KUNIT_CASE(t_unplug),
	KUNIT_CASE(t_battery_gone), KUNIT_CASE(t_no_battery_driver),
	KUNIT_CASE(t_bus_error), KUNIT_CASE(t_short_timeout), KUNIT_CASE(t_given_back),
	KUNIT_CASE(t_unbind), KUNIT_CASE(t_refuses), KUNIT_CASE(t_broadcasts),
	{ }
};

static struct kunit_suite suite = {
	.name = "isl9238", .init = bench_init, .exit = bench_exit, .test_cases = cases,
};
kunit_test_suite(suite);
MODULE_DESCRIPTION("ISL9238 driver tests");
MODULE_LICENSE("GPL");
