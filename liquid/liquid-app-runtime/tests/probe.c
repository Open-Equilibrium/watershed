#include <IOKit/IOKitLib.h>
#include <errno.h>
#include <libproc.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/event.h>
#include <sys/mount.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <sys/sysctl.h>
#include <sys/utsname.h>
#include <time.h>
#include <unistd.h>

int csops(pid_t, unsigned, void *, size_t);
int gethostuuid(unsigned char *, const struct timespec *);

enum { SIGNING_STATE = 0, SIGNING_HASH = 5, SIGNING_NAME = 11 };
enum { USER_INITIATED = 0x800, OF_THE_PROCESS = 0x20, OF_A_LOOP = 0x400, ERRORS_ONLY = 0x2 };

struct kevent_qos_s {
  uint64_t ident;
  int16_t filter;
  uint16_t flags;
  int32_t qos;
  uint64_t udata;
  uint32_t fflags;
  uint32_t xflags;
  int64_t data;
  uint64_t ext[4];
};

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

static int watched(pid_t other) {
  struct kevent end;
  EV_SET(&end, other, EVFILT_PROC, EV_ADD, NOTE_EXIT | NOTE_EXEC, 0, NULL);
  int events = kqueue();
  return events >= 0 && kevent(events, &end, 1, NULL, 0, NULL) == 0;
}

static int watched_by(int call, uint64_t queue, unsigned kind, pid_t other) {
  struct kevent_qos_s end = {.ident = other, .filter = EVFILT_PROC, .flags = EV_ADD | EV_RECEIPT,
      .qos = USER_INITIATED, .fflags = NOTE_EXIT};
  struct kevent_qos_s receipt = {0};
  int told = syscall(call, queue, &end, 1, &receipt, 1, NULL, NULL, kind | ERRORS_ONLY);
  return told == 1 && receipt.data == 0;
}

static int ranked(pid_t other) {
  errno = 0;
  getpriority(PRIO_PROCESS, other);
  return errno == 0;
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
  tell("the signing name of a program", csops(other, SIGNING_NAME, space, sizeof space) == 0);
  tell("the signing hash of a program", csops(other, SIGNING_HASH, space, 20) == 0);
  tell("the signing state of a program", csops(other, SIGNING_STATE, space, 4) == 0);
  tell("the group of a program", getpgid(other) > 0);
  tell("the session of a program", getsid(other) > 0);
  tell("the priority of a program", ranked(other));
  tell("the end of a program", watched(other));
  tell("the end of a program from the process's queue", watched_by(SYS_kevent_qos, -1, OF_THE_PROCESS, other));
  tell("the end of a program from a loop's queue", watched_by(SYS_kevent_id, 1, OF_A_LOOP, other));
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
