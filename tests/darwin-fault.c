// An isolated Intel Darwin signal-context probe, not a runtime fault handler.
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/mman.h>
#include <sys/ucontext.h>
#include <unistd.h>

extern int probe_read(void *);
extern int probe_write(void *);
extern const char read_fault, write_fault, resume_fault;

// All three exits use the original return address. The only context change
// the handler has to make is to move the instruction pointer past the fault.
__asm__(
    ".text\n"
    ".globl _probe_read, _read_fault\n"
    "_probe_read:\n"
    "_read_fault: movzbl (%rdi), %eax\n"
    "retq\n"
    ".globl _probe_write, _write_fault\n"
    "_probe_write:\n"
    "_write_fault: movb $42, (%rdi)\n"
    "xorl %eax, %eax\n"
    "retq\n"
    ".globl _resume_fault\n"
    "_resume_fault: movl $-1, %eax\n"
    "retq\n"
);

static void *guard;
static volatile sig_atomic_t reads, writes, last;

static void recover(int sig, siginfo_t *info, void *context) {
    ucontext_t *u = context;
    if (info->si_addr != guard || !u || !u->uc_mcontext) _exit(2);
    uintptr_t ip = u->uc_mcontext->__ss.__rip;
    if (ip == (uintptr_t)&read_fault) reads++;
    else if (ip == (uintptr_t)&write_fault) writes++;
    else _exit(3);
    last = sig;
    u->uc_mcontext->__ss.__rip = (uintptr_t)&resume_fault;
}

int main(void) {
    size_t page = (size_t)sysconf(_SC_PAGESIZE);
    guard = mmap(NULL, page, PROT_NONE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (guard == MAP_FAILED) { perror("mmap"); return 1; }
    struct sigaction action = {.sa_sigaction = recover, .sa_flags = SA_SIGINFO}, bus, segv;
    sigemptyset(&action.sa_mask);
    if (sigaction(SIGBUS, &action, &bus) || sigaction(SIGSEGV, &action, &segv)) { perror("sigaction"); return 1; }

    unsigned char ordinary = 17;
    if (probe_read(&ordinary) != 17 || probe_write(&ordinary) != 0 || ordinary != 42) return 4;
    for (int i = 0; i < 8; i++) {
        if (probe_read(guard) != -1 || probe_write(guard) != -1) return 5;
    }
    if (reads != 8 || writes != 8 || probe_read(&ordinary) != 42) return 6;
    if (sigaction(SIGBUS, &bus, NULL) || sigaction(SIGSEGV, &segv, NULL)) { perror("restore sigaction"); return 1; }
    if (munmap(guard, page)) { perror("munmap"); return 1; }
    printf("Recovered %d reads and %d writes; last signal: %s; normal access still works\n",
        (int)reads, (int)writes, last == SIGBUS ? "SIGBUS" : "SIGSEGV");
    return 0;
}
