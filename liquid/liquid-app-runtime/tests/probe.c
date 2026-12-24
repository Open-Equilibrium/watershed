#include <IOKit/IOKitLib.h>
#include <libproc.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/syscall.h>
#include <sys/sysctl.h>
#include <sys/utsname.h>
#include <time.h>
#include <unistd.h>

int gethostuuid(unsigned char *, const struct timespec *);

static char space[1 << 20];

static void tell(const char *what, int seen) {
  if (seen) puts(what);
}

static int kernel(int *name, unsigned count) {
  size_t size = sizeof space;
  return sysctl(name, count, space, &size, NULL, 0) == 0 && size > 0;
}

static int named(const char *name) {
  size_t size = sizeof space;
  return sysctlbyname(name, space, &size, NULL, 0) == 0 && size > 0;
}

int main(int count, char **words) {
  if (count != 3) return 2;
  pid_t other = atoi(words[1]);
  struct utsname system = {0};
  struct timespec now = {0};
  io_iterator_t devices = 0;

  tell("the running programs", proc_listpids(PROC_ALL_PIDS, 0, space, sizeof space) > 0);
  tell("the running programs from the kernel", kernel((int[]){CTL_KERN, KERN_PROC, KERN_PROC_ALL, 0}, 4));
  tell("the path of a program", proc_pidpath(other, space, PROC_PIDPATHINFO_MAXSIZE) > 0);
  tell("the name of a program", proc_name(other, space, sizeof space) > 0);
  memset(space, 0, sizeof space);
  tell("the arguments of a program", kernel((int[]){CTL_KERN, KERN_PROCARGS2, other}, 3) &&
      memmem(space, sizeof space, words[2], strlen(words[2])) != NULL);
  tell("the name of the Mac", gethostname(space, 256) == 0 && space[0]);
  tell("the name of the Mac from uname", uname(&system) == 0 && system.nodename[0]);
  tell("the hardware ID", gethostuuid((unsigned char *)space, &now) == 0);
  tell("the hardware ID from the kernel", named("kern.uuid"));
  tell("the kind of Mac", named("hw.model"));
  tell("the version of macOS", named("kern.osproductversion"));
  io_service_t mac = IOServiceGetMatchingService(0, IOServiceMatching("IOPlatformExpertDevice"));
  tell("the serial number", mac &&
      IORegistryEntryCreateCFProperty(mac, CFSTR("IOPlatformSerialNumber"), NULL, 0) != NULL);
  tell("the devices", IORegistryCreateIterator(0, kIOServicePlane, kIORegistryIterateRecursively, &devices) == 0 &&
      IOIteratorNext(devices));
  tell("the disks", syscall(SYS_getfsstat64, space, sizeof space, MNT_NOWAIT) > 0);
  tell("the disks from the older call", syscall(SYS_getfsstat, space, sizeof space, MNT_NOWAIT) > 0);
  tell("the name of the person's account", getlogin() != NULL);
  puts("asked everything");
  return 0;
}
