// SPDX-License-Identifier: GPL-2.0-only
/*
 * The S2MM005 driver against two pretend USB-C ports, with the real ISL9238 driver
 * behind them. The ports keep the real ones' ways: they sleep while empty, agree on
 * 5 V by themselves, and do what they are told, also when it is wrong: that both
 * ports let power in, or one does that is wet or gives power, is counted.
 */
#include <kunit/test.h>
#include <linux/delay.h>
#include <linux/i2c.h>
#include <linux/power_supply.h>
#include <linux/property.h>
#include <linux/unaligned.h>
#include <linux/usb/pd.h>

struct bench;

struct port {
	struct bench *k;
	struct i2c_adapter adap;
	struct i2c_client *client;
	/* what is plugged in */
	bool in, source, pd, replugs;
	u8 rp, shorted, water;
	u32 pdo[7];
	int pdos;
	/* the chip */
	bool path, dead_switch, broken;
	u8 policy, request, wanted;
	unsigned long when, gone_until, last;	/* the next step; detached; last heard of */
	u8 answer[4];
	int restarts, requests, paths;
};

struct bench {
	struct port p[2];
	struct i2c_adapter adap;
	struct i2c_client *charger;
	spinlock_t lock;
	u16 c[256];
	int both, wrong;
};

static bool attached(struct port *p)
{
	return p->in && !time_before(jiffies, p->gone_until);
}

static void step(struct port *p)
{
	if (!attached(p)) {
		p->policy = 0;
		p->request = 0;
		p->when = jiffies + msecs_to_jiffies(500);
		return;
	}
	if (!p->pd || !p->when || time_before(jiffies, p->when))
		return;
	p->when = 0;
	p->request = p->wanted ?: 1;
	p->wanted = 0;
	p->policy = 21;
}

static bool power(struct bench *k)
{
	int i;

	for (i = 0; i < 2; i++)
		if (attached(&k->p[i]) && !k->p[i].source && k->p[i].path && !k->p[i].dead_switch)
			return true;
	return false;
}

static void judge(struct bench *k)
{
	int i;

	k->both += k->p[0].path && k->p[1].path;
	for (i = 0; i < 2; i++)
		k->wrong += k->p[i].path && k->p[i].in &&
			    (k->p[i].source || k->p[i].shorted || (k->p[i].water & 0xa0) == 0x80);
}

static void command(struct port *p, const u8 *c, int len)
{
	if (c[0] != 3)
		return;
	if (c[1] == 0x91 && len == 6) {
		p->path = c[3];
		p->paths++;
		if (!c[3])
			p->dead_switch = false;
		p->k->wrong += c[2] || c[4] || c[5] != c[3] << 1;
		judge(p->k);
	} else if (c[1] == 0x92) {
		memcpy(p->answer, (u8[]){ 0, p->path, 0, p->path }, 4);
	} else if (c[1] == 3) {
		p->wanted = c[2];
	} else if (c[1] == 2 && c[2] == 19) {
		p->requests++;
		p->policy = 20;
		p->when = jiffies + msecs_to_jiffies(300);
	} else if (c[1] == 2 && c[2] == 17) {
		p->restarts++;
		p->policy = 17;
		p->request = p->wanted = 0;
		p->when = jiffies + msecs_to_jiffies(1500);
		if (p->replugs)
			p->gone_until = jiffies + msecs_to_jiffies(400);
	} else {
		p->k->wrong++;
	}
}

static void fill(struct port *p, u16 reg, u8 *b, int len)
{
	u8 r[32] = {};
	int i;

	if (reg == 0x14) {
		memcpy(r, p->answer, 4);
	} else if (reg == 0x20) {
		r[0] = p->policy;
		r[1] = attached(p) ? 0x42 : 0x44;
		r[2] = 0xff;
		r[3] = attached(p) | (attached(p) && p->source) << 1 |
		       (p->in ? p->rp : 1) << 3 | p->shorted << 5;
	} else if (reg == 0x60) {
		r[0] = p->water;
	} else if (reg == 0x240) {
		put_unaligned_le16(0x1242, r);
		put_unaligned_le32(p->request << 28, r + 4);
	} else if (reg == 0x260) {
		/* It keeps what the last charger said, as the real one may */
		put_unaligned_le16(p->pdos << 12 | 0x1a1, r);
		for (i = 0; i < p->pdos; i++)
			put_unaligned_le32(p->pdo[i], r + 4 + 4 * i);
	} else {
		p->k->wrong++;
	}
	memcpy(b, r, min(len, 32));
}

static int port_xfer(struct i2c_adapter *adap, struct i2c_msg *m, int n)
{
	struct port *p = i2c_get_adapdata(adap);
	bool asleep;

	usleep_range(100, 200);
	guard(spinlock)(&p->k->lock);
	step(p);
	asleep = !p->in && time_after(jiffies, p->last + msecs_to_jiffies(200));
	p->last = jiffies;
	if (m[0].addr != 0x33 || p->broken || asleep)
		return -ENXIO;
	if (n == 1 && m[0].len > 2 && get_unaligned_be16(m[0].buf) == 0x10)
		command(p, m[0].buf + 2, m[0].len - 2);
	else if (n == 2 && m[0].len == 2 && (m[1].flags & I2C_M_RD))
		fill(p, get_unaligned_be16(m[0].buf), m[1].buf, m[1].len);
	else
		p->k->wrong++;
	return n;
}

static u32 port_func(struct i2c_adapter *adap)
{
	return I2C_FUNC_I2C;
}

static const struct i2c_algorithm port_algo = { .xfer = port_xfer, .functionality = port_func };

static s32 chg_xfer(struct i2c_adapter *adap, u16 addr, unsigned short flags, char rw, u8 reg,
		    int size, union i2c_smbus_data *d)
{
	struct bench *k = i2c_get_adapdata(adap);

	if (addr != 0x09 || size != I2C_SMBUS_WORD_DATA)
		return -ENXIO;
	guard(spinlock)(&k->lock);
	if (rw == I2C_SMBUS_WRITE)
		k->c[reg] = d->word;
	else if (reg == 0x4d)
		d->word = power(k) ? BIT(14) | 4 << 8 : 14 << 8;
	else
		d->word = k->c[reg];
	return 0;
}

static u32 chg_func(struct i2c_adapter *adap)
{
	return I2C_FUNC_SMBUS_WORD_DATA;
}

static const struct i2c_algorithm chg_algo = { .smbus_xfer = chg_xfer, .functionality = chg_func };

static const struct software_node port_nodes[2] = { { .name = "t-port0" }, { .name = "t-port1" } };
static const struct software_node_ref_args supplies[] = {
	SOFTWARE_NODE_REFERENCE(&port_nodes[0]), SOFTWARE_NODE_REFERENCE(&port_nodes[1]),
};
static const struct property_entry cell_props[] = {
	PROPERTY_ENTRY_STRING("compatible", "simple-battery"),
	PROPERTY_ENTRY_U32("constant-charge-current-max-microamp", 3000000),
	PROPERTY_ENTRY_U32("constant-charge-voltage-max-microvolt", 8696000),
	{ }
};
static const struct software_node cell_node = { .name = "t-cell2", .properties = cell_props };
static const struct property_entry chg_props[] = {
	PROPERTY_ENTRY_REF("monitored-battery", &cell_node),
	PROPERTY_ENTRY_REF_ARRAY("power-supplies", supplies),
	{ }
};
static const struct software_node chg_node = { .name = "t-charger2", .properties = chg_props };
static const struct software_node *nodes[] = {
	&port_nodes[0], &port_nodes[1], &cell_node, &chg_node, NULL
};

/* The user's own charger, as read on the tablet */
static void plug(struct port *p)
{
	static const u32 pdo[] = { 0x0801912c, 0x0002d12c, 0x0004b12c, 0x0006412c,
				   0xc8dc213c, 0xc940213c, 0xc9a4213c };

	guard(spinlock)(&p->k->lock);
	memcpy(p->pdo, pdo, sizeof(pdo));
	p->pdos = 7;
	p->pd = p->in = true;
	p->rp = 3;
	p->when = jiffies + msecs_to_jiffies(500);
	judge(p->k);
}

static void unplug(struct port *p)
{
	guard(spinlock)(&p->k->lock);
	p->in = p->source = p->pd = false;
	step(p);
}

static int bench_init(struct kunit *t)
{
	struct bench *k = kunit_kzalloc(t, sizeof(*k), GFP_KERNEL);
	int i;

	KUNIT_ASSERT_NOT_NULL(t, k);
	t->priv = k;
	spin_lock_init(&k->lock);
	k->c[0x3e] = 0x1800; k->c[0x4c] = 0x0880; k->c[0xfe] = 0x49; k->c[0xff] = 0x0c;
	k->c[0x3f] = 0x0054;		/* as the firmware leaves it with nothing in */
	KUNIT_ASSERT_EQ(t, software_node_register_node_group(nodes), 0);
	for (i = 0; i < 2; i++) {
		k->p[i].k = k;
		k->p[i].water = 0xa1;
		k->p[i].adap.owner = THIS_MODULE;
		k->p[i].adap.algo = &port_algo;
		strscpy(k->p[i].adap.name, "port", sizeof(k->p[i].adap.name));
		i2c_set_adapdata(&k->p[i].adap, &k->p[i]);
		KUNIT_ASSERT_EQ(t, i2c_add_adapter(&k->p[i].adap), 0);
	}
	k->adap.owner = THIS_MODULE;
	k->adap.algo = &chg_algo;
	strscpy(k->adap.name, "charger", sizeof(k->adap.name));
	i2c_set_adapdata(&k->adap, k);
	KUNIT_ASSERT_EQ(t, i2c_add_adapter(&k->adap), 0);
	return 0;
}

static void bench_exit(struct kunit *t)
{
	struct bench *k = t->priv;
	int i;

	KUNIT_EXPECT_EQ(t, k->both, 0);		/* whatever the test was about */
	KUNIT_EXPECT_EQ(t, k->wrong, 0);
	if (k->charger)
		i2c_unregister_device(k->charger);
	for (i = 0; i < 2; i++) {
		if (k->p[i].client)
			i2c_unregister_device(k->p[i].client);
		i2c_del_adapter(&k->p[i].adap);
	}
	i2c_del_adapter(&k->adap);
	software_node_unregister_node_group(nodes);
}

static struct bench *start(struct kunit *t)
{
	struct bench *k = t->priv;
	int i;

	for (i = 0; i < 2; i++) {
		struct i2c_board_info info = { I2C_BOARD_INFO("s2mm005", 0x33),
					       .swnode = &port_nodes[i] };

		k->p[i].client = i2c_new_client_device(&k->p[i].adap, &info);
		KUNIT_ASSERT_FALSE(t, IS_ERR(k->p[i].client));
		KUNIT_ASSERT_NOT_NULL_MSG(t, k->p[i].client->dev.driver, "port %d not started", i);
	}
	{
		struct i2c_board_info info = { I2C_BOARD_INFO("isl9238", 0x09),
					       .swnode = &chg_node };

		k->charger = i2c_new_client_device(&k->adap, &info);
		KUNIT_ASSERT_FALSE(t, IS_ERR(k->charger));
		KUNIT_ASSERT_NOT_NULL_MSG(t, k->charger->dev.driver, "charger not started");
	}
	msleep(3000);
	return k;
}

static int prop(struct port *p, enum power_supply_property what)
{
	union power_supply_propval v = { .intval = -1 };
	struct power_supply *psy;
	char name[48];
	int ret;

	snprintf(name, sizeof(name), "s2mm005-%s", dev_name(&p->client->dev));
	psy = power_supply_get_by_name(name);
	ret = psy ? power_supply_get_property(psy, what, &v) : -ENODEV;
	if (psy)
		power_supply_put(psy);
	return ret ?: v.intval;
}

#define EXPECT_POWER(t, p, mv, ma) do { \
	KUNIT_EXPECT_EQ(t, prop(p, POWER_SUPPLY_PROP_ONLINE), (mv) > 0); \
	KUNIT_EXPECT_EQ(t, prop(p, POWER_SUPPLY_PROP_VOLTAGE_MAX), (mv) * 1000); \
	KUNIT_EXPECT_EQ(t, prop(p, POWER_SUPPLY_PROP_CURRENT_MAX), (ma) * 1000); \
	KUNIT_EXPECT_EQ(t, power((p)->k), (mv) > 0); \
	KUNIT_EXPECT_EQ(t, (p)->k->c[0x3f], ((ma) ?: 100) & 0x1ffc); \
} while (0)

static void t_in_from_the_start(struct kunit *t)
{
	struct bench *k = t->priv;
	struct port *p = &k->p[1];

	plug(p);
	p->path = true; p->policy = 21; p->request = 4; p->when = 0;
	k->c[0x3f] = 0x04e0;
	start(t);
	msleep(30000);
	EXPECT_POWER(t, p, 20000, 1250);
	KUNIT_EXPECT_EQ(t, prop(p, POWER_SUPPLY_PROP_USB_TYPE), POWER_SUPPLY_USB_TYPE_PD);
	KUNIT_EXPECT_EQ(t, p->paths + p->requests + p->restarts, 0);	/* nothing to do */
	KUNIT_EXPECT_EQ(t, k->p[0].paths, 0);
}

static void t_plugged_in_later(struct kunit *t)
{
	struct bench *k = start(t);
	struct port *p = &k->p[1];
	int i;

	EXPECT_POWER(t, p, 0, 0);
	msleep(600000);
	KUNIT_EXPECT_EQ(t, p->paths, 0);
	for (i = 1; i <= 3; i++) {
		plug(p);
		msleep(8000);
		EXPECT_POWER(t, p, 20000, 1250);
		KUNIT_EXPECT_EQ(t, p->request, 4);
		KUNIT_EXPECT_EQ(t, p->requests, i);
		KUNIT_EXPECT_EQ(t, p->restarts, 0);
		msleep(3600000);
		KUNIT_EXPECT_EQ(t, p->paths, 2 * i - 1);	/* and left alone */
		unplug(p);
		msleep(3000);
		EXPECT_POWER(t, p, 0, 0);
		KUNIT_EXPECT_FALSE(t, p->path);
	}
}

static void t_two_chargers(struct kunit *t)
{
	struct bench *k = start(t);

	plug(&k->p[0]);
	msleep(8000);
	plug(&k->p[1]);
	msleep(60000);
	EXPECT_POWER(t, &k->p[0], 20000, 1250);
	KUNIT_EXPECT_FALSE(t, k->p[1].path);
	KUNIT_EXPECT_EQ(t, prop(&k->p[1], POWER_SUPPLY_PROP_ONLINE), 0);
	unplug(&k->p[0]);
	msleep(10000);
	EXPECT_POWER(t, &k->p[1], 20000, 1250);
	KUNIT_EXPECT_FALSE(t, k->p[0].path);
	plug(&k->p[0]);
	msleep(60000);
	EXPECT_POWER(t, &k->p[1], 20000, 1250);
}

/* As after the update to 0.8.0-alpha8.3: attached, nothing agreed on, no power */
static void t_stuck_after_a_restart(struct kunit *t)
{
	struct bench *k = t->priv;
	struct port *p = &k->p[1];

	plug(p);
	p->when = 0; p->path = true; p->dead_switch = true;
	start(t);
	KUNIT_EXPECT_FALSE(t, power(k));
	msleep(12000);
	EXPECT_POWER(t, p, 20000, 1250);
	KUNIT_EXPECT_EQ(t, p->restarts, 1);
}

static void t_firmware_left_both_on(struct kunit *t)
{
	struct bench *k = t->priv;

	plug(&k->p[1]);
	k->p[0].path = k->p[1].path = true;
	start(t);
	msleep(10000);
	EXPECT_POWER(t, &k->p[1], 20000, 1250);
	KUNIT_EXPECT_FALSE(t, k->p[0].path);
	k->both = 0;		/* that was the firmware */
}

static void t_without_pd(struct kunit *t)
{
	static const int ma[] = { 100, 500, 1500, 2000 };
	struct bench *k = start(t);
	struct port *p = &k->p[0];
	int i, n;

	for (i = 1; i < 4; i++) {
		plug(p);
		p->pd = false;
		p->rp = i;
		p->replugs = i == 3;	/* our tries look like a new charger */
		n = p->restarts;
		msleep(120000);
		EXPECT_POWER(t, p, 5000, ma[i]);
		KUNIT_EXPECT_EQ(t, prop(p, POWER_SUPPLY_PROP_USB_TYPE), POWER_SUPPLY_USB_TYPE_C);
		KUNIT_EXPECT_LE(t, p->restarts - n, 3);
		n = p->paths;
		msleep(3600000);
		KUNIT_EXPECT_EQ(t, p->paths, n);	/* no interruptions after that */
		unplug(p);
		msleep(20000);
	}
}

static void t_other_chargers(struct kunit *t)
{
	static const struct { u32 pdo[4]; int best, mv, ma; } v[] = {
		{ { PDO_FIXED(5000, 3000, 0) }, 1, 5000, 2000 },
		{ { PDO_FIXED(5000, 3000, 0), PDO_FIXED(9000, 2000, 0) }, 2, 9000, 2000 },
		{ { PDO_FIXED(5000, 3000, 0), PDO_FIXED(9000, 3000, 0), PDO_FIXED(20000, 500, 0) },
		  2, 9000, 2000 },
		{ { PDO_FIXED(5000, 3000, 0), PDO_FIXED(15000, 3000, 0), PDO_FIXED(20000, 1000, 0) },
		  2, 15000, 1666 },
		{ { PDO_FIXED(5000, 3000, 0), PDO_FIXED(20000, 5000, 0), PDO_FIXED(28000, 5000, 0) },
		  2, 20000, 1250 },
		{ { PDO_FIXED(5000, 900, 0), PDO_VAR(5000, 20000, 3000) }, 1, 5000, 900 },
	};
	struct bench *k = start(t);
	struct port *p = &k->p[0];
	int i;

	for (i = 0; i < ARRAY_SIZE(v); i++) {
		plug(p);
		memcpy(p->pdo, v[i].pdo, sizeof(v[i].pdo));
		for (p->pdos = 0; p->pdos < 4 && v[i].pdo[p->pdos]; p->pdos++)
			;
		msleep(15000);
		KUNIT_EXPECT_EQ_MSG(t, p->request, v[i].best, "charger %d", i);
		EXPECT_POWER(t, p, v[i].mv, v[i].ma);
		unplug(p);
		msleep(15000);
	}
}

static void t_not_from_these(struct kunit *t)
{
	struct bench *k = start(t);
	struct port *p = &k->p[0];

	plug(p);			/* a USB stick: power goes the other way */
	p->source = true;
	msleep(30000);
	EXPECT_POWER(t, p, 0, 0);
	unplug(p);
	msleep(5000);
	p->shorted = 1;
	plug(p);
	msleep(30000);
	EXPECT_POWER(t, p, 0, 0);
	p->shorted = 2;
	msleep(5000);
	EXPECT_POWER(t, p, 0, 0);
	p->shorted = 0;
	p->water = 0x81;
	msleep(30000);
	EXPECT_POWER(t, p, 0, 0);
	KUNIT_EXPECT_EQ(t, p->paths, 0);
	p->water = 0xa1;		/* dry again */
	msleep(12000);
	EXPECT_POWER(t, p, 20000, 1250);
}

static void t_bus_error(struct kunit *t)
{
	struct bench *k = start(t);

	plug(&k->p[0]);
	msleep(8000);
	k->p[0].broken = true;
	unplug(&k->p[0]);
	plug(&k->p[1]);
	msleep(60000);
	/* Nobody knows whether the first is off, so the second has to wait */
	KUNIT_EXPECT_FALSE(t, k->p[1].path);
	k->p[0].broken = false;
	msleep(15000);
	KUNIT_EXPECT_FALSE(t, k->p[0].path);
	EXPECT_POWER(t, &k->p[1], 20000, 1250);
}

static void t_driver_goes(struct kunit *t)
{
	struct bench *k = start(t);
	struct port *p = &k->p[0];
	int n;

	plug(p);
	msleep(8000);
	n = p->paths;
	/* First: Linux keeps the names of a supply's suppliers by reference */
	i2c_unregister_device(k->charger);
	k->charger = NULL;
	i2c_unregister_device(p->client);
	p->client = NULL;
	msleep(60000);
	KUNIT_EXPECT_TRUE(t, p->path);		/* the machine may be running from it */
	KUNIT_EXPECT_EQ(t, p->paths, n);
}

static void t_no_chip(struct kunit *t)
{
	struct bench *k = t->priv;
	struct i2c_board_info info = { I2C_BOARD_INFO("s2mm005", 0x33) };
	struct i2c_client *c;

	k->p[0].broken = true;
	c = i2c_new_client_device(&k->p[0].adap, &info);
	KUNIT_ASSERT_FALSE(t, IS_ERR(c));
	KUNIT_EXPECT_NULL(t, c->dev.driver);
	i2c_unregister_device(c);
}

static struct kunit_case cases[] = {
	KUNIT_CASE(t_in_from_the_start), KUNIT_CASE(t_plugged_in_later), KUNIT_CASE(t_two_chargers),
	KUNIT_CASE(t_stuck_after_a_restart), KUNIT_CASE(t_firmware_left_both_on),
	KUNIT_CASE(t_without_pd), KUNIT_CASE(t_other_chargers), KUNIT_CASE(t_not_from_these),
	KUNIT_CASE(t_bus_error), KUNIT_CASE(t_driver_goes), KUNIT_CASE(t_no_chip),
	{ }
};

static struct kunit_suite suite = {
	.name = "s2mm005", .init = bench_init, .exit = bench_exit, .test_cases = cases,
};
kunit_test_suite(suite);
MODULE_DESCRIPTION("S2MM005 driver tests");
MODULE_LICENSE("GPL");
