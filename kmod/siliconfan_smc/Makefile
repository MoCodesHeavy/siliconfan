# Out-of-tree build: make            (against the running kernel)
#                    make KVER=<ver> (against another installed kernel's headers)
obj-m := siliconfan_smc.o
KVER ?= $(shell uname -r)
KDIR ?= /lib/modules/$(KVER)/build

all:
	$(MAKE) -C $(KDIR) M=$(CURDIR) modules

clean:
	$(MAKE) -C $(KDIR) M=$(CURDIR) clean
