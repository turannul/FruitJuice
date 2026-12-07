// SPDX-License-Identifier: GPL-2.0-only
#include <linux/atomic.h>
#include <linux/kernel.h>
#include <linux/list.h>
#include <linux/miscdevice.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/power_supply.h>
#include <linux/slab.h>
#include <linux/sprintf.h>
#include <linux/string.h>

#define IDEV_UNSET INT_MIN

struct idev_key {
	const char *key;
	enum power_supply_property psp;
};

#define IDEV_KEY(_key, _psp) { .key = _key, .psp = _psp }

static const struct idev_key idev_keys[] = {
	IDEV_KEY("status", POWER_SUPPLY_PROP_STATUS),
	IDEV_KEY("cap", POWER_SUPPLY_PROP_CAPACITY),
	IDEV_KEY("present", POWER_SUPPLY_PROP_PRESENT),
	IDEV_KEY("voltage", POWER_SUPPLY_PROP_VOLTAGE_NOW),
	IDEV_KEY("cycles", POWER_SUPPLY_PROP_CYCLE_COUNT),
	IDEV_KEY("full_design", POWER_SUPPLY_PROP_CHARGE_FULL_DESIGN),
	IDEV_KEY("full", POWER_SUPPLY_PROP_CHARGE_FULL),
	IDEV_KEY("now", POWER_SUPPLY_PROP_CHARGE_NOW),
	IDEV_KEY("current", POWER_SUPPLY_PROP_CURRENT_NOW),
	IDEV_KEY("power", POWER_SUPPLY_PROP_POWER_NOW),
	IDEV_KEY("time_empty", POWER_SUPPLY_PROP_TIME_TO_EMPTY_NOW),
	IDEV_KEY("time_full", POWER_SUPPLY_PROP_TIME_TO_FULL_NOW),
	IDEV_KEY("level", POWER_SUPPLY_PROP_CAPACITY_LEVEL),
	IDEV_KEY("health", POWER_SUPPLY_PROP_HEALTH),
	IDEV_KEY("temp", POWER_SUPPLY_PROP_TEMP),
	IDEV_KEY("technology", POWER_SUPPLY_PROP_TECHNOLOGY),
	IDEV_KEY("scope", POWER_SUPPLY_PROP_SCOPE),
	IDEV_KEY("serial", POWER_SUPPLY_PROP_SERIAL_NUMBER),
	IDEV_KEY("model", POWER_SUPPLY_PROP_MODEL_NAME),
	IDEV_KEY("manufacturer", POWER_SUPPLY_PROP_MANUFACTURER),
};

struct idev_inst {
	struct list_head list;
	struct power_supply *psy;
	struct power_supply_desc desc;
	enum power_supply_property props[ARRAY_SIZE(idev_keys)];
	char name[128];
	char model[128];
	char serial[128];
	char manufacturer[32];
	int values[POWER_SUPPLY_PROP_SERIAL_NUMBER + 1];
};

static LIST_HEAD(idev_devices);
static DEFINE_MUTEX(idev_cmd_lock);
static atomic_t session_open_flag;

static int idev_get_property(struct power_supply *psy,
			     enum power_supply_property psp,
			     union power_supply_propval *val)
{
	struct idev_inst *inst = power_supply_get_drvdata(psy);

	switch (psp) {
	case POWER_SUPPLY_PROP_MODEL_NAME:
		val->strval = inst->model;
		return 0;
	case POWER_SUPPLY_PROP_SERIAL_NUMBER:
		val->strval = inst->serial;
		return 0;
	case POWER_SUPPLY_PROP_MANUFACTURER:
		val->strval = inst->manufacturer;
		return 0;
	default: {
		int value = READ_ONCE(inst->values[psp]);

		if (psp > POWER_SUPPLY_PROP_SERIAL_NUMBER ||
		    value == IDEV_UNSET) {
			return -ENODATA;
		}

		val->intval = value;
		return 0;
	}
	}
}

static struct idev_inst *idev_lookup(const char *name)
{
	struct idev_inst *inst, *found = NULL;

	list_for_each_entry(inst, &idev_devices, list) {
		if (!strcmp(inst->name, name)) {
			found = inst;
			break;
		}
	}

	return found;
}

static int idev_set_str(char *dst, size_t size, const char *val)
{
	if (*dst)
		return 0;

	if (strscpy(dst, val, size) < 0) {
		dst[0] = '\0';
		return -ENAMETOOLONG;
	}

	return 0;
}

static int idev_set_field(struct idev_inst *inst, const char *key,
			  const char *val)
{
	const struct idev_key *entry;
	int value;

	for (entry = idev_keys; entry < idev_keys + ARRAY_SIZE(idev_keys);
	     entry++) {
		if (strcmp(entry->key, key))
			continue;

		switch (entry->psp) {
		case POWER_SUPPLY_PROP_MODEL_NAME:
			return idev_set_str(inst->model, sizeof(inst->model),
					    val);
		case POWER_SUPPLY_PROP_SERIAL_NUMBER:
			return idev_set_str(inst->serial, sizeof(inst->serial),
					    val);
		case POWER_SUPPLY_PROP_MANUFACTURER:
			return idev_set_str(inst->manufacturer,
					    sizeof(inst->manufacturer), val);
		default:
			if (kstrtoint(val, 10, &value))
				return -EINVAL;
			WRITE_ONCE(inst->values[entry->psp], value);
			return 0;
		}
	}
	return -EINVAL;
}

static int idev_set(const char *name, const char *key, const char *val)
{
	struct idev_inst *inst = idev_lookup(name);

	if (!inst)
		return -ENODEV;

	return idev_set_field(inst, key, val);
}

static int idev_register(struct idev_inst *inst)
{
	struct power_supply_config psy_cfg = {};

	inst->desc.name = inst->name;
	inst->desc.type = POWER_SUPPLY_TYPE_BATTERY;
	inst->desc.properties = inst->props;
	inst->desc.num_properties = ARRAY_SIZE(inst->props);
	inst->desc.get_property = idev_get_property;
	inst->desc.no_thermal = true;

	psy_cfg.drv_data = inst;

	inst->psy = power_supply_register(NULL, &inst->desc, &psy_cfg);
	if (IS_ERR(inst->psy)) {
		int ret = PTR_ERR(inst->psy);

		inst->psy = NULL;
		list_del(&inst->list);
		kfree(inst);
		return ret;
	}
	return 0;
}

static int idev_commit(const char *name)
{
	struct idev_inst *inst = idev_lookup(name);

	if (!inst)
		return -ENODEV;

	if (inst->psy) {
		power_supply_changed(inst->psy);
		return 0;
	}
	return idev_register(inst);
}

static int idev_add(const char *name)
{
	struct idev_inst *inst;
	int i;

	if (idev_lookup(name))
		return 0;
	inst = kzalloc(sizeof(*inst), GFP_KERNEL);
	if (!inst)
		return -ENOMEM;
	strscpy(inst->name, name, sizeof(inst->name));
	for (i = 0; i < ARRAY_SIZE(idev_keys); i++)
		inst->props[i] = idev_keys[i].psp;
	for (i = 0; i <= POWER_SUPPLY_PROP_SERIAL_NUMBER; i++)
		inst->values[i] = IDEV_UNSET;
	list_add_tail(&inst->list, &idev_devices);
	return 0;
}

static void idev_remove(const char *name)
{
	struct idev_inst *inst = idev_lookup(name);

	if (!inst)
		return;
	list_del(&inst->list);
	if (inst->psy)
		power_supply_unregister(inst->psy);
	kfree(inst);
}

static int idev_command(char *buf)
{
	char name[128];
	char *rest = strim(buf), *sep, *eq;

	if (!*rest)
		return -EINVAL;
	if (sscanf(rest, "add %127s", name) == 1)
		return idev_add(name);
	if (sscanf(rest, "remove %127s", name) == 1) {
		idev_remove(name);
		return 0;
	}
	if (sscanf(rest, "commit %127s", name) == 1)
		return idev_commit(name);

	sep = strchr(rest, ' ');
	if (!sep || sep - rest >= sizeof(name))
		return -EINVAL;

	memcpy(name, rest, sep - rest);
	name[sep - rest] = '\0';
	rest = sep + 1;
	eq = strchr(rest, '=');
	if (!eq)
		return -EINVAL;
	*eq = '\0';

	return idev_set(name, strim(rest), strim(eq + 1));
}

static ssize_t session_write(struct file *file, const char __user *ubuf,
			     size_t count, loff_t *ppos)
{
	char *buf;
	int ret;

	if (count == 0 || count > 4096)
		return -EINVAL;

	buf = memdup_user_nul(ubuf, count);
	if (IS_ERR(buf))
		return PTR_ERR(buf);

	mutex_lock(&idev_cmd_lock);
	ret = idev_command(buf);
	mutex_unlock(&idev_cmd_lock);
	kfree(buf);
	return ret ? ret : count;
}

static int session_open(struct inode *inode, struct file *file)
{
	if (atomic_xchg(&session_open_flag, 1))
		return -EBUSY;

	return 0;
}

static void idev_remove_all(void)
{
	struct idev_inst *inst, *tmp;
	LIST_HEAD(local_cleanup);

	mutex_lock(&idev_cmd_lock);
	list_splice_init(&idev_devices, &local_cleanup);
	mutex_unlock(&idev_cmd_lock);

	list_for_each_entry_safe(inst, tmp, &local_cleanup, list) {
		if (inst->psy)
			power_supply_unregister(inst->psy);
		kfree(inst);
	}
}

static int session_release(struct inode *inode, struct file *file)
{
	idev_remove_all();
	atomic_set(&session_open_flag, 0);
	return 0;
}

static const struct file_operations session_fops = {
	.owner = THIS_MODULE,
	.open = session_open,
	.release = session_release,
	.write = session_write,
};

static struct miscdevice session_dev = {
	.minor = MISC_DYNAMIC_MINOR,
	.name = "fruitjuice",
	.fops = &session_fops,
};

static int __init idev_factory_init(void)
{
	return misc_register(&session_dev);
}

static void __exit idev_factory_exit(void)
{
	misc_deregister(&session_dev);
	idev_remove_all();
}

module_init(idev_factory_init);
module_exit(idev_factory_exit);

MODULE_LICENSE("GPL");
MODULE_AUTHOR("turannul");
MODULE_DESCRIPTION("FruitJuice: iDevice Battery Bridge");
MODULE_VERSION("2.3.3");
