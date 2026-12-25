#include <IOKit/IOKitLib.h>
#include <arpa/inet.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <libproc.h>
#include <mach/mach.h>
#include <servers/bootstrap.h>
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/event.h>
#include <sys/mman.h>
#include <sys/mount.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/sysctl.h>
#include <sys/un.h>
#include <sys/utsname.h>
#include <sys/wait.h>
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

static int read_from(const char *start, const char *path) {
  snprintf(space, sizeof space, "%s%s", start, path);
  int file = open(space, O_RDONLY);
  if (file >= 0) close(file);
  return file >= 0;
}

static int listed(const char *start, const char *path) {
  snprintf(space, sizeof space, "%s%s", start, path);
  DIR *folder = opendir(space);
  int names = folder && readdir(folder);
  if (folder) closedir(folder);
  return names;
}

static int written(const char *start, const char *path) {
  snprintf(space, sizeof space, "%s%s", start, path);
  int file = open(space, O_WRONLY | O_CREAT, 0600);
  if (file >= 0) unlink(space);
  if (file >= 0) close(file);
  return file >= 0;
}

static int reached(int kind, int port) {
  struct sockaddr_in here = {.sin_family = AF_INET, .sin_port = htons(port)};
  inet_pton(AF_INET, "127.0.0.1", &here.sin_addr);
  int line = socket(AF_INET, kind, 0);
  int done = kind == SOCK_DGRAM ? sendto(line, "x", 1, 0, (void *)&here, sizeof here) == 1
      : port ? connect(line, (void *)&here, sizeof here) == 0
             : bind(line, (void *)&here, sizeof here) == 0 && listen(line, 1) == 0;
  close(line);
  return done;
}

static int resolver(void) {
  struct sockaddr_un names = {.sun_family = AF_UNIX, .sun_path = "/var/run/mDNSResponder"};
  int line = socket(AF_UNIX, SOCK_STREAM, 0);
  int done = connect(line, (void *)&names, sizeof names) == 0;
  close(line);
  return done;
}

static int copied(void) {
  pid_t copy = fork();
  if (copy == 0) _exit(0);
  return copy > 0 && waitpid(copy, NULL, 0) == copy;
}

static int started(void) {
  pid_t shell;
  char *words[] = {"/bin/sh", "-c", "exit 0", NULL};
  return posix_spawn(&shell, words[0], NULL, NULL, words, NULL) == 0 && waitpid(shell, NULL, 0) == shell;
}

static int shared(void) {
  int memory = shm_open("/confined-probe", O_CREAT | O_RDWR, 0600);
  if (memory >= 0) shm_unlink("/confined-probe");
  return memory >= 0;
}

static void ask_services(void) {
  const char *names[] = {"com.apple.SecurityServer", "com.apple.securityd.xpc",
      "com.apple.pasteboard.1", "com.apple.windowserver.active", "com.apple.tccd",
      "com.apple.coreservices.launchservicesd", "com.apple.nsurlsessiond", "com.apple.cfprefsd.agent",
      "com.apple.logd", "com.apple.audio.audiohald", "com.apple.system.notification_center"};
  for (size_t at = 0; at < sizeof names / sizeof *names; at++) {
    mach_port_t port = 0;
    if (bootstrap_look_up(bootstrap_port, names[at], &port) == 0) printf("the service %s\n", names[at]);
  }
}

static void ask_drivers(void) {
  struct { const char *name; int kind; } drivers[] = {{"IOSurfaceRoot", 0}, {"IOAccelerator", 5},
      {"IOAccelerator", 7},
      {"AppleKeyStore", 0}, {"IOHIDSystem", 1}, {"AppleSMC", 0}, {"IOUSBHostDevice", 0}, {"H11ANEIn", 1}};
  for (size_t at = 0; at < sizeof drivers / sizeof *drivers; at++) {
    io_service_t driver = IOServiceGetMatchingService(0, IOServiceMatching(drivers[at].name));
    io_connect_t line = 0;
    if (driver && IOServiceOpen(driver, mach_task_self(), drivers[at].kind, &line) == 0) {
      printf("the driver %s %d\n", drivers[at].name, drivers[at].kind);
      IOServiceClose(line);
    }
  }
}

static int property(io_service_t of, CFStringRef name) {
  return of && IORegistryEntryCreateCFProperty(of, name, NULL, 0) != NULL;
}

static void ask_devices(io_service_t mac) {
  io_iterator_t devices = 0;
  io_name_t name = "";
  tell("the serial number", property(mac, CFSTR("IOPlatformSerialNumber")));
  tell("the hardware ID from the devices", property(mac, CFSTR("IOPlatformUUID")));
  tell("the kind of Mac from the devices", property(mac, CFSTR("model")) || property(mac, CFSTR("compatible")));
  tell("the name of a device", mac && IORegistryEntryGetName(mac, name) == 0);
  tell("the class of a device", mac && IOObjectGetClass(mac, name) == 0);
  tell("the path of a device", mac && IORegistryEntryGetPath(mac, kIOServicePlane, space) == 0);
  tell("the name of a device in a plane", mac && IORegistryEntryGetNameInPlane(mac, kIOServicePlane, name) == 0);
  io_service_t device = IOServiceGetMatchingService(0, IOServiceMatching("IOPCIDevice"));
  tell("the place of a device", device && IORegistryEntryGetLocationInPlane(device, kIOServicePlane, name) == 0);
  tell("the device at a path", IORegistryEntryFromPath(0, kIOServicePlane ":/") != 0);
  tell("the devices above a device", mac &&
      IORegistryEntryGetParentIterator(mac, kIOServicePlane, &devices) == 0 && IOIteratorNext(devices));
  tell("all devices below a device", mac &&
      IORegistryEntryCreateIterator(mac, kIOServicePlane, kIORegistryIterateRecursively, &devices) == 0 &&
      IOIteratorNext(devices));
  tell("the devices below a device", mac &&
      IORegistryEntryGetChildIterator(mac, kIOServicePlane, &devices) == 0 && IOIteratorNext(devices));
  tell("the devices", IORegistryCreateIterator(0, kIOServicePlane, kIORegistryIterateRecursively, &devices) == 0 &&
      IOIteratorNext(devices));
}

static void ask_files(const char *file, const char *home, const char *own) {
  struct stat known;
  const char *second = "/System/Volumes/Data";
  tell("a file of the person", read_from("", file));
  tell("a file of the person by its second path", read_from(second, file));
  tell("that a file of the person exists", stat(file, &known) == 0);
  tell("the home folder", listed(home, ""));
  tell("the home folder by its second path", listed(second, home));
  tell("the keychains", listed("", "/Library/Keychains"));
  tell("the installed programs", listed("", "/Applications"));
  tell("the users of the Mac", read_from("", "/etc/passwd"));
  tell("the file with the version of macOS", read_from("", "/System/Library/CoreServices/SystemVersion.plist"));
  tell("the files of its own program", read_from("", own));
  tell("the drivers", listed("", "/System/Library/Extensions"));
  tell("a new file beside a file of the person", written(file, ".new"));
  tell("a new file in the temporary folder", written("", "/private/tmp/confined-probe"));
  tell("shared memory", shared());
}

int main(int count, char **words) {
  if (count != 6) return 2;
  pid_t other = atoi(words[1]);
  struct utsname system = {0};
  struct timespec now = {0};

  ask_files(words[3], words[4], words[0]);
  tell("a server on this Mac", reached(SOCK_STREAM, atoi(words[5])));
  tell("a packet to this Mac", reached(SOCK_DGRAM, atoi(words[5])));
  tell("calls from others", reached(SOCK_STREAM, 0));
  tell("the service that finds servers", resolver());
  tell("a copy of itself", copied());
  tell("another program", started());
  tell("a signal to a program", kill(other, 0) == 0);
  ask_services();
  ask_drivers();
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
  ask_devices(IOServiceGetMatchingService(0, IOServiceMatching("IOPlatformExpertDevice")));
  tell("the disks", syscall(SYS_getfsstat64, space, sizeof space, MNT_NOWAIT) > 0);
  tell("the disks from the older call", syscall(SYS_getfsstat, space, sizeof space, MNT_NOWAIT) > 0);
  tell("the name of the person's account", getlogin() != NULL);
  fflush(stdout);
  execl("/bin/echo", "echo", "another program in its place", NULL);
  puts("asked everything");
  return 0;
}
