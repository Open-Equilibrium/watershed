#include <libproc.h>
#include <mach/mach_time.h>
#include <stdio.h>
#include <stdlib.h>

int main(int count, char **given) {
  mach_timebase_info_data_t base;
  mach_timebase_info(&base);
  double ms = (double)base.numer / base.denom / 1e6;
  printf("{");
  for (int at = 1, shown = 0; at < count; at++) {
    struct rusage_info_v6 use;
    if (proc_pid_rusage(atoi(given[at]), RUSAGE_INFO_V6, (rusage_info_t *)&use) != 0) continue;
    printf("%s\"%s\":{\"mb\":%.1f,\"cpu\":%.1f,\"idle\":%llu,\"wake\":%llu,\"mj\":%.1f}", shown++ ? "," : "", given[at],
           use.ri_phys_footprint / 1048576.0, (use.ri_user_time + use.ri_system_time) * ms, use.ri_pkg_idle_wkups,
           use.ri_interrupt_wkups, use.ri_energy_nj / 1e6);
  }
  printf("}\n");
}
