// SPDX-License-Identifier: AGPL-3.0-only
// Experiment: the kernel's pool of random numbers on Android 7.
#include <errno.h>
#include <fcntl.h>
#include <linux/random.h>
#include <poll.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

static double now(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec + t.tv_nsec / 1e9;
}

static int count(int fd) {
  int bits = -1;
  return ioctl(fd, RNDGETENTCNT, &bits) ? -errno : bits;
}

int main(int argc, char **argv) {
  int fd = open("/dev/urandom", O_RDONLY);
  unsigned char byte;
  const char *what = argc > 1 ? argv[1] : "ask";
  if (!strcmp(what, "ask")) {
    long got = syscall(__NR_getrandom, &byte, 1, GRND_NONBLOCK);
    printf("getrandom: %s\n", got == 1 ? "there" : strerror(errno));
    struct pollfd random = {open("/dev/random", O_RDONLY), POLLIN, 0};
    double start = now();
    int ready = poll(&random, 1, 60000);
    printf("poll(/dev/random): %d after %.3f s, entropy %d\n", ready, now() - start, count(fd));
  } else if (!strcmp(what, "wait")) {
    // As ensure_dev_urandom_is_initialized of AWS-LC.
    double start = now();
    int bits, least = 4096, most = 0;
    while ((bits = count(fd)) < 256 && now() - start < 60) {
      if (bits < least) least = bits;
      if (bits > most) most = bits;
      usleep(250000);
    }
    printf("wait for 256 bits: %s after %.1f s, before that %d to %d\n",
           bits >= 256 ? "there" : "GAVE UP", now() - start, least, most);
  } else if (!strcmp(what, "drain")) {
    unsigned char buffer[64];
    for (;;) {
      if (read(fd, buffer, sizeof buffer) < 0) return 1;
      usleep(20000);
    }
  } else if (!strcmp(what, "add")) {
    static struct {
      int entropy_count, buf_size;
      unsigned char buf[512];
    } more = {4096, 512, {0}};
    read(fd, more.buf, sizeof more.buf);
    int before = count(fd);
    int failed = ioctl(open("/dev/random", O_RDWR), RNDADDENTROPY, &more);
    printf("added: %s, entropy %d to %d\n", failed ? strerror(errno) : "ok", before, count(fd));
  }
  return 0;
}
