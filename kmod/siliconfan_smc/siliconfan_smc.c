// SPDX-License-Identifier: GPL-2.0-only OR MIT
/*
 * siliconfan_smc - read-only access to Apple SMC sensor keys for SiliconFan.
 *
 * /dev/siliconfan_smc (root only, 0600). Write one command, then read the reply to EOF:
 *   "list"          -> "#count N\n" then "KEY TYPE SIZE\n" for every key that is READABLE and
 *                      not FUNCTION (spaces in TYPE sent as '_').
 *   "read K1 K2 ..." (<= 256 keys) -> "K hexbytes\n", "K !EPERM\n" (not listed) or "K !E<n>\n".
 *
 * Safety: this module never writes to the SMC. It only calls apple_smc_get_key_by_index,
 * apple_smc_get_key_info and apple_smc_read, all of which take the macsmc driver's own lock.
 */
#include <linux/bsearch.h>
#include <linux/delay.h>
#include <linux/fs.h>
#include <linux/miscdevice.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/of.h>
#include <linux/of_platform.h>
#include <linux/platform_device.h>
#include <linux/slab.h>
#include <linux/sort.h>
#include <linux/uaccess.h>
#include <linux/mfd/macsmc.h>

#define CMD_MAX 4096
#define RESP_MAX (64 * 1024)
#define READ_MAX 256
#define VALUE_MAX 32

struct sf_key {
	smc_key key;
	u32 type;
	u8 size;
};

static struct platform_device *smc_pdev;
static struct apple_smc *smc;

/* Allowed set, built once (sorted by key for bsearch). */
static DEFINE_MUTEX(keys_lock);
static struct sf_key *keys;
static unsigned int nkeys;

struct sf_file {
	char *resp;
	size_t len;
};

static int cmp_key(const void *a, const void *b)
{
	const struct sf_key *x = a, *y = b;

	return x->key < y->key ? -1 : x->key > y->key;
}

/* Walks every SMC key once; read-only calls only. Caller holds keys_lock. */
static int build_keys(void)
{
	struct apple_smc_key_info info;
	struct sf_key *k;
	unsigned int i, n = 0;
	smc_key key;

	if (keys)
		return 0;
	k = kvcalloc(smc->key_count, sizeof(*k), GFP_KERNEL);
	if (!k)
		return -ENOMEM;
	for (i = 0; i < smc->key_count; i++) {
		if (apple_smc_get_key_by_index(smc, i, &key) < 0)
			continue;
		if (apple_smc_get_key_info(smc, key, &info) < 0)
			continue;
		if (!(info.flags & APPLE_SMC_READABLE) || (info.flags & APPLE_SMC_FUNCTION))
			continue;
		if (info.size == 0 || info.size > VALUE_MAX)
			continue;
		k[n].key = key;
		k[n].type = info.type_code;
		k[n].size = info.size;
		n++;
		cond_resched();
		if ((i & 63) == 63)
			msleep(1); /* keep the SMC responsive for macsmc_hwmon and fan control */
	}
	sort(k, n, sizeof(*k), cmp_key, NULL);
	keys = k;
	nkeys = n;
	return 0;
}

static void put_fourcc(char *out, u32 v, bool underscore)
{
	int i;

	for (i = 0; i < 4; i++) {
		char c = (v >> (24 - 8 * i)) & 0xff;

		out[i] = (underscore && c == ' ') ? '_' : c;
	}
	out[4] = '\0';
}

static bool parse_key(const char *s, smc_key *key)
{
	int i;

	for (i = 0; i < 4; i++)
		if (s[i] < 0x21 || s[i] > 0x7e)
			return false;
	if (s[4] && s[4] != ' ' && s[4] != '\n')
		return false;
	*key = ((u32)s[0] << 24) | ((u32)s[1] << 16) | ((u32)s[2] << 8) | (u32)s[3];
	return true;
}

static size_t do_list(char *out)
{
	size_t len = scnprintf(out, RESP_MAX, "#count %u\n", smc->key_count);
	char k[5], t[5];
	unsigned int i;

	for (i = 0; i < nkeys && len < RESP_MAX - 32; i++) {
		put_fourcc(k, keys[i].key, false);
		put_fourcc(t, keys[i].type, true);
		len += scnprintf(out + len, RESP_MAX - len, "%s %s %u\n", k, t, keys[i].size);
	}
	return len;
}

static size_t do_read(char *out, const char *args)
{
	struct sf_key probe, *hit;
	u8 val[VALUE_MAX];
	size_t len = 0;
	int count = 0, ret, j;
	char k[5];

	while (*args && count < READ_MAX && len < RESP_MAX - 2 * VALUE_MAX - 16) {
		while (*args == ' ')
			args++;
		if (!*args || *args == '\n')
			break;
		if (strnlen(args, 5) < 4 || !parse_key(args, &probe.key)) {
			len += scnprintf(out + len, RESP_MAX - len, "%.4s !EINVAL\n", args);
		} else {
			put_fourcc(k, probe.key, false);
			hit = bsearch(&probe, keys, nkeys, sizeof(*keys), cmp_key);
			if (!hit) {
				len += scnprintf(out + len, RESP_MAX - len, "%s !EPERM\n", k);
			} else {
				ret = apple_smc_read(smc, hit->key, val, hit->size);
				if (ret < 0) {
					len += scnprintf(out + len, RESP_MAX - len, "%s !E%d\n", k, -ret);
				} else {
					len += scnprintf(out + len, RESP_MAX - len, "%s ", k);
					for (j = 0; j < hit->size; j++)
						len += scnprintf(out + len, RESP_MAX - len, "%02x", val[j]);
					len += scnprintf(out + len, RESP_MAX - len, "\n");
				}
			}
		}
		count++;
		while (*args && *args != ' ' && *args != '\n')
			args++;
	}
	return len;
}

static int sf_open(struct inode *inode, struct file *f)
{
	struct sf_file *p = kzalloc(sizeof(*p), GFP_KERNEL);

	if (!p)
		return -ENOMEM;
	p->resp = kvmalloc(RESP_MAX, GFP_KERNEL);
	if (!p->resp) {
		kfree(p);
		return -ENOMEM;
	}
	f->private_data = p;
	return 0;
}

static int sf_release(struct inode *inode, struct file *f)
{
	struct sf_file *p = f->private_data;

	kvfree(p->resp);
	kfree(p);
	return 0;
}

static ssize_t sf_write(struct file *f, const char __user *ubuf, size_t n, loff_t *off)
{
	struct sf_file *p = f->private_data;
	char *cmd;
	int ret;

	if (n == 0 || n > CMD_MAX)
		return -EINVAL;
	cmd = memdup_user_nul(ubuf, n);
	if (IS_ERR(cmd))
		return PTR_ERR(cmd);

	mutex_lock(&keys_lock);
	ret = build_keys();
	if (ret < 0) {
		p->len = scnprintf(p->resp, RESP_MAX, "!E%d\n", -ret);
	} else if (!strncmp(cmd, "list", 4) && (cmd[4] == '\0' || cmd[4] == '\n')) {
		p->len = do_list(p->resp);
	} else if (!strncmp(cmd, "read ", 5)) {
		p->len = do_read(p->resp, cmd + 5);
	} else {
		p->len = scnprintf(p->resp, RESP_MAX, "!EINVAL\n");
	}
	mutex_unlock(&keys_lock);

	kfree(cmd);
	f->f_pos = 0;
	return n;
}

static ssize_t sf_read(struct file *f, char __user *ubuf, size_t n, loff_t *off)
{
	struct sf_file *p = f->private_data;

	return simple_read_from_buffer(ubuf, n, off, p->resp, p->len);
}

static const struct file_operations sf_fops = {
	.owner = THIS_MODULE,
	.open = sf_open,
	.release = sf_release,
	.read = sf_read,
	.write = sf_write,
	.llseek = noop_llseek,
};

static struct miscdevice sf_misc = {
	.minor = MISC_DYNAMIC_MINOR,
	.name = "siliconfan_smc",
	.fops = &sf_fops,
	.mode = 0600,
};

static int __init sf_init(void)
{
	struct device_node *np = of_find_compatible_node(NULL, NULL, "apple,smc");

	smc_pdev = np ? of_find_device_by_node(np) : NULL;
	of_node_put(np);
	smc = smc_pdev ? platform_get_drvdata(smc_pdev) : NULL;
	if (!smc) {
		if (smc_pdev)
			put_device(&smc_pdev->dev);
		pr_info("siliconfan_smc: no Apple SMC found\n");
		return -ENODEV;
	}
	return misc_register(&sf_misc);
}

static void __exit sf_exit(void)
{
	misc_deregister(&sf_misc);
	kvfree(keys);
	put_device(&smc_pdev->dev);
}

module_init(sf_init);
module_exit(sf_exit);

MODULE_LICENSE("Dual MIT/GPL");
MODULE_SOFTDEP("pre: macsmc");
MODULE_DESCRIPTION("SiliconFan read-only SMC sensor access");
MODULE_AUTHOR("MoCodesHeavy");
