// Linux AArch64 syscall ABI, without a libc wrapper or host-specific headers.
static long call(long nr, long a, long b, long c, long d, long e, long f) {
    register long x8 __asm__("x8") = nr;
    register long x0 __asm__("x0") = a;
    register long x1 __asm__("x1") = b;
    register long x2 __asm__("x2") = c;
    register long x3 __asm__("x3") = d;
    register long x4 __asm__("x4") = e;
    register long x5 __asm__("x5") = f;
    __asm__ volatile("svc #0" : "+r"(x0) : "r"(x8), "r"(x1), "r"(x2), "r"(x3), "r"(x4), "r"(x5) : "memory");
    return x0;
}

// Guest buffers that cross into a guard page must answer EFAULT and leave the
// readable part untouched, for the file calls and for every other syscall
// that reads or writes through a guest pointer. Valid pointers must keep
// working. Each check has its own result code; 42 means all of them held.
int Java_id_tinydroid_syscalltest_MainActivity_checkBuffers(void *env, void *cls) {
    const long page = 4096, efault = -14;
    char uname_buf[390];
    long ts[2] = {0, 0};
    int fds[2] = {-1, -1};
    int timer_id = -1;
    long p = call(222, 0, 2 * page, 3, 0x22, -1, 0);
    if (p < 0) return 1;
    long fd = call(56, -100, (long)"/dev/zero", 0, 0, 0, 0);
    int result = 42;
    volatile unsigned char *last = (void *)(p + page - 1);
    long cross = p + page - 4;
    long guard = p + page;
    if (fd < 0) { result = 2; goto done; }
    *last = 0x5a;
    if (call(226, p + page, page, 1, 0, 0, 0) != 0) { result = 3; goto done; }
    if (call(63, fd, p + page - 1, 2, 0, 0, 0) != efault || *last != 0x5a) { result = 4; goto done; }
    if (call(278, p + page - 1, 2, 0, 0, 0, 0) != efault || *last != 0x5a) { result = 5; goto done; }
    if (call(226, p + page, page, 0, 0, 0, 0) != 0) { result = 6; goto done; }
    if (call(65, fd, p + page - 8, 1, 0, 0, 0) != efault) { result = 7; goto done; }
    long vec[2] = {p + page - 1, 2};
    if (call(65, fd, (long)vec, 1, 0, 0, 0) != efault || *last != 0x5a) { result = 8; goto done; }
    if (call(226, p + page, page, 3, 0, 0, 0) != 0) { result = 9; goto done; }
    if (call(65, fd, (long)vec, 1, 0, 0, 0) != 2 || *last != 0) { result = 10; goto done; }

    // The second page is a guard page again for the remaining pointers.
    if (call(226, p + page, page, 0, 0, 0, 0) != 0) { result = 11; goto done; }
    *last = 0x5a;
    // Structs the kernel writes: fstat, uname, clock_gettime, getcwd.
    if (call(80, fd, cross, 0, 0, 0, 0) != efault || *last != 0x5a) { result = 12; goto done; }
    if (call(160, cross, 0, 0, 0, 0, 0) != efault || *last != 0x5a) { result = 13; goto done; }
    if (call(113, 1, cross, 0, 0, 0, 0) != efault || *last != 0x5a) { result = 14; goto done; }
    if (call(17, cross, 4096, 0, 0, 0, 0) != efault || *last != 0x5a) { result = 15; goto done; }
    // Descriptor arrays and event structures: pipe, socketpair, epoll, ppoll.
    if (call(59, cross, 0, 0, 0, 0, 0) != efault) { result = 16; goto done; }
    if (call(199, 1, 1, 0, cross, 0, 0) != efault) { result = 17; goto done; }
    long ep = call(20, 0, 0, 0, 0, 0, 0);
    if (ep < 0) { result = 18; goto done; }
    if (call(21, ep, 1, fd, cross, 0, 0) != efault) { result = 19; goto done; }
    call(57, ep, 0, 0, 0, 0, 0);
    if (call(73, cross, 1, 0, 0, 0, 0) != efault) { result = 20; goto done; }
    // Paths, names and message headers are read from guest memory.
    if (call(56, -100, guard, 0, 0, 0, 0) != efault) { result = 21; goto done; }
    if (call(167, 15, guard, 0, 0, 0, 0) != efault) { result = 22; goto done; }
    if (call(211, fd, guard, 0, 0, 0, 0) != efault) { result = 23; goto done; }
    if (call(212, fd, guard, 0, 0, 0, 0) != efault) { result = 24; goto done; }
    if (call(269, fd, cross, 1, 0, 0, 0) != efault) { result = 25; goto done; }
    // Words the kernel reads or writes in place: futex, sigaction, timers.
    if (call(98, guard, 0, 0, 0, 0, 0) != efault) { result = 26; goto done; }
    if (call(134, 10, 0, cross, 0, 0, 0) != efault) { result = 27; goto done; }
    if (call(107, 1, cross, (long)&timer_id, 0, 0, 0) != efault) { result = 28; goto done; }
    if (call(132, cross, 0, 0, 0, 0, 0) != efault) { result = 29; goto done; }
    if (call(101, cross, 0, 0, 0, 0, 0) != efault) { result = 30; goto done; }
    // Socket addresses, directory entries, links and terminal sizes.
    long addr_len = 16;
    if (call(207, fd, p, 1, 0, cross, (long)&addr_len) != efault || *last != 0x5a) { result = 31; goto done; }
    if (call(61, fd, cross, 128, 0, 0, 0) != efault) { result = 32; goto done; }
    if (call(78, -100, (long)"/proc/self/exe", cross, 128, 0, 0) != efault || *last != 0x5a) { result = 33; goto done; }
    if (call(29, fd, 0x541b, p + page - 2, 0, 0, 0) != efault) { result = 34; goto done; }
    if (call(232, p, page, guard, 0, 0, 0) != efault) { result = 35; goto done; }
    if (call(168, p + page - 2, 0, 0, 0, 0, 0) != efault) { result = 36; goto done; }
    // A clone that would write the new tid through a bad pointer.
    if (call(220, 0x10000 | 0x100000, 0, p + page - 2, 0, 0, 0) != efault) { result = 37; goto done; }
    // process_vm_readv into a buffer that crosses into the guard page.
    long local_vec[2] = {p + page - 1, 2};
    long remote_vec[2] = {p, 2};
    if (call(270, 4321, (long)local_vec, 1, (long)remote_vec, 1, 0) != efault || *last != 0x5a) { result = 38; goto done; }

    // The same calls with valid pointers still work.
    if (call(160, (long)uname_buf, 0, 0, 0, 0, 0) != 0 || uname_buf[0] != 'L') { result = 39; goto done; }
    if (call(113, 1, (long)ts, 0, 0, 0, 0) != 0) { result = 40; goto done; }
    if (call(80, fd, (long)uname_buf, 0, 0, 0, 0) != 0) { result = 41; goto done; }
    if (call(59, (long)fds, 0, 0, 0, 0, 0) != 0 || fds[0] < 0 || fds[1] < 0) { result = 44; goto done; }
    call(57, fds[0], 0, 0, 0, 0, 0);
    call(57, fds[1], 0, 0, 0, 0, 0);
    if (call(107, 1, 0, (long)&timer_id, 0, 0, 0) != 0 || timer_id < 0) { result = 45; goto done; }
    call(111, timer_id, 0, 0, 0, 0, 0);
    // Stable JNI table slots (NewStringUTF, ExceptionCheck, ExceptionClear).
    // A terminator in the last mapped byte is valid; replacing it makes
    // the next byte inaccessible and must not crash the host.
    void **jni = *(void ***)env;
    void *(*new_string_utf)(void *, const char *) = jni[167];
    unsigned char (*exception_check)(void *) = jni[228];
    void (*exception_clear)(void *) = jni[17];
    last[-1] = 'x'; *last = 0;
    if (!new_string_utf(env, (const char *)last - 1) || exception_check(env)) { result = 46; goto done; }
    *last = 'y';
    if (new_string_utf(env, (const char *)last - 1) || !exception_check(env)) { result = 47; goto done; }
    exception_clear(env);
    *last = 0;
    if (!new_string_utf(env, (const char *)last - 1) || exception_check(env)) { result = 48; goto done; }
    void *(*new_string)(void *, const unsigned short *, int) = jni[163];
    void (*get_region)(void *, void *, int, int, unsigned short *) = jni[220];
    void (*get_utf_region)(void *, void *, int, int, char *) = jni[221];
    int (*string_length)(void *, void *) = jni[164];
    unsigned short *edge = (void *)(guard - 2);
    *edge = 0x03a9;
    void *str = new_string(env, edge, 1);
    if (!str || string_length(env, str) != 1 || exception_check(env)) { result = 49; goto done; }
    if (new_string(env, edge, 2) || !exception_check(env)) { result = 50; goto done; }
    exception_clear(env);
    *edge = 0x1234;
    get_region(env, str, 0, 1, (void *)(guard - 1));
    if (!exception_check(env) || *edge != 0x1234) { result = 51; goto done; }
    exception_clear(env);
    get_utf_region(env, str, 0, 1, (char *)edge);
    if (!exception_check(env) || *edge != 0x1234) { result = 52; goto done; }
    exception_clear(env);
    get_region(env, str, 0, 1, edge);
    if (exception_check(env) || *edge != 0x03a9) { result = 53; goto done; }
    unsigned char bytes[3] = {0, 0, 1};
    get_utf_region(env, str, 0, 1, (char *)bytes);
    if (exception_check(env) || bytes[0] != 0xce || bytes[1] != 0xa9 || bytes[2] != 0) { result = 54; goto done; }
    void *(*new_int_array)(void *, int) = jni[179];
    void (*get_int_region)(void *, void *, int, int, int *) = jni[203];
    void (*set_int_region)(void *, void *, int, int, const int *) = jni[211];
    void *array = new_int_array(env, 2);
    int input[2] = {7, 99}, output[2] = {0, 0};
    int *int_edge = (void *)(guard - 4);
    if (!array || exception_check(env)) { result = 55; goto done; }
    set_int_region(env, array, 0, 2, input);
    if (exception_check(env)) { result = 56; goto done; }
    *int_edge = 1234;
    get_int_region(env, array, 0, 2, int_edge);
    if (!exception_check(env) || *int_edge != 1234) { result = 57; goto done; }
    exception_clear(env);
    set_int_region(env, array, 0, 2, int_edge);
    if (!exception_check(env)) { result = 58; goto done; }
    exception_clear(env);
    get_int_region(env, array, 0, 2, output);
    if (exception_check(env) || output[0] != 7 || output[1] != 99) { result = 59; goto done; }
    set_int_region(env, array, 1, 1, int_edge);
    if (exception_check(env)) { result = 60; goto done; }
    get_int_region(env, array, 1, 1, output);
    if (exception_check(env) || output[0] != 1234) { result = 61; goto done; }
    // Both no-access and readable-but-not-writable guest flag pointers
    // must be rejected without allocating or returning a copy.
    typedef void *(*copy_fn)(void *, void *, unsigned char *);
    copy_fn copy[5] = {jni[165], jni[169], jni[187], jni[222], jni[224]};
    for (int k = 0; k < 5; k++) {
        void *ref = (k == 2 || k == 3) ? array : str;
        if (copy[k](env, ref, (void *)guard) || !exception_check(env)) { result = 62 + k; goto done; }
        exception_clear(env);
    }
    if (call(226, guard, page, 3, 0, 0, 0) != 0) { result = 67; goto done; }
    unsigned char *flag = (void *)guard;
    *flag = 0x5a;
    if (call(226, guard, page, 1, 0, 0, 0) != 0) { result = 68; goto done; }
    if (copy[2](env, array, flag) || !exception_check(env) || *flag != 0x5a) { result = 69; goto done; }
    exception_clear(env);
    void (*release_int)(void *, void *, int *, int) = jni[195];
    void (*release_utf)(void *, void *, const char *) = jni[170];
    unsigned char is_copy = 0;
    int *elements = copy[2](env, array, &is_copy);
    if (!elements || exception_check(env) || is_copy != 1 || elements[0] != 7) { result = 70; goto done; }
    release_int(env, array, elements, 2);
    const unsigned char *text = copy[1](env, str, 0);
    if (!text || exception_check(env) || text[0] != 0xce || text[1] != 0xa9) { result = 71; goto done; }
    release_utf(env, str, (const char *)text);
    result = 42;
done:
    if (fd >= 0) call(57, fd, 0, 0, 0, 0, 0);
    call(215, p, 2 * page, 0, 0, 0, 0);
    return result;
}
