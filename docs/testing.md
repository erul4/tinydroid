# Testing

    tests/semua.sh              # everything that is quick enough
    tests/semua.sh suite adb    # only these

This prints a line for each test, and then what went wrong; in that case it ends with an error. The logs are in `target/tes`. A test is good if it ends with `0 failed` or `all the same`; how many checks it has changes all the time.

- [What you need](#what-you-need)
- [Correctness](#correctness)
- [The suite with other settings](#the-suite-with-other-settings)
- [Trying something by hand](#trying-something-by-hand)
- [Adding a test](#adding-a-test)
- [Windows and the browser](#windows-and-the-browser)
- [Speed and memory](#speed-and-memory)
- [Finding out why](#finding-out-why)
- [Android's own tests](#androids-own-tests)
- [Random use](#random-use)

## What you need

A program in `target/quick` and an image in `image/`, as [building.md](building.md#from-nothing-to-the-home-screen) describes, and:

    sudo apt install ffmpeg openssl python3-pil fonts-noto-cjk fonts-noto-color-emoji
    tools/dev/fdroid.sh         # seven apps from F-Droid that the tests open, 42 MB

Tests with web pages also need Chromium or Chrome. The fonts are for the tests of Korean letters and of emoji: letters that the image lacks come from the computer, and other fonts put them together differently.

A computer has one device ([usage.md](usage.md#one-device-per-computer)), and that holds for tests too. They run one after the other. In a development build, a device that a script starts waits until no other one runs, so two scripts at the same time take turns instead of failing. In a container they need the `/dev/full` of the computer (`docker run -v /dev/full:/dev/full`).

The [rule about automation](usage.md#what-tinydroid-does-not-do-and-why) holds for tests as well. The apps in `tests/` are debuggable, so scripts can use them. A released app can be opened by a script, watched and measured, but not touched.

## Correctness

| Script | What it checks |
|---|---|
| `P=quick tests/suite.sh` | the runtime from the inside, by an app that calls it (`tests/suite`), then web pages, and an image that knows only English and Indonesian; `WEB=0` leaves those two out |
| `P=quick tests/one.sh` | one device per computer: a second start, changes of the app while others try, a killed device, starts from other namespaces and from Docker, two tabs of a browser, and the Windows program under Wine if it is there |
| `tests/adb.sh target/quick/tinydroid image` | the real `adb` against the device |
| `P=quick tests/bagian.sh` | apps that consist of several APKs, in all kinds of archives |
| `tests/tautan.sh target/quick/tinydroid image` | an app that signs in through the browser of the computer |
| `tests/pergi.sh target/quick/tinydroid image` | apps that go away, come back, or crash |
| `tests/ulang.sh target/quick/tinydroid image` | an app that ends its process and starts itself again |
| `P=quick tests/mati.sh 5` | what is on the disk after the process was killed |
| `tests/full.sh`, as root | databases on a disk that is full |
| `tests/rusak.sh target/quick/tinydroid` | damaged index files, and an app that does not answer |
| `tests/simpan.sh` | the suite three times, with translated Java code that is kept between starts |
| `tests/simpan-rusak.sh target/quick/tinydroid` | the same code damaged, cut off, or from another version |
| `tests/tambal.sh target/quick/tinydroid` | the same code when modules that an app loads later have changed |
| `tests/together.sh` | what only shows where several parts meet: packed photos that several threads draw, kept code while objects move, two versions of an app, finalizers that wait |
| `tests/services.sh` | system services that several threads use at the same time, with short turns and slow files |
| `tests/acak.sh [first] [count]` | random Java programs: translated, interpreted, and on the JVM of the computer |
| `tests/avc.sh`, `tests/hevc.sh` | H.264 and H.265 streams with many settings, bit for bit against ffmpeg |
| `python3 tests/lang.py` | the texts that people see: each has its translation, none is left over, and both have the same places for names and numbers; `-v` lists what is missing |
| `cargo test --profile quick -p tinydroid-core jit` | the ARM64 translator against the interpreter |
| `python3 tests/patterns.py > /tmp/p.txt; TINYDROID_PATTERNS=/tmp/p.txt TINYDROID_SYS=$PWD/image cargo test --profile quick -p tinydroid-core patterns` | regular expressions against those of the ICU of this computer, which Android has them from |
| `cargo test --profile quick -p tinydroid-core -p tinydroid` | unit tests; with `TINYDROID_SYS=$PWD/image` also those that need fonts and ICU data from the image |

`tests/suite.sh` takes more arguments for the program. `--prop debug.tes=word,word` runs only the tests with these words in their names.

## The suite with other settings

`plain` runs the suite with a program as in a package, which knows no options for tests.

These variables make rare paths common. `semua.sh` uses some of them for `suite2` and `suite3`.

| Variable | Effect |
|---|---|
| `TINYDROID_HANDS='4!'` | extra cores come and go as often as they can |
| `TINYDROID_PAINT=check` | every partial frame is compared with a full one |
| `TINYDROID_STRIPS=check` | every frame is drawn by several threads and by one, and compared; `0`: always by one |
| `TINYDROID_GC=512` | a garbage collection for every 512 KiB |
| `TINYDROID_STEPS=100` | the collector always marks in small steps |
| `TINYDROID_OLD=0` | packed pages are packed again at once, not after 30 seconds |
| `TINYDROID_PHOTOS=0` | a picture that came from a JPEG loses its pixels as soon as nobody holds it, and is decoded again when somebody looks |
| `TINYDROID_JAVA=16` | the Java heap gets its dictionary once 16 of its pages are packed, not 2048 |
| `TINYDROID_ANSWERS=1` | there is hardly room for the answers to what a number in a DEX file stands for, so they are looked up again and again |
| `TINYDROID_NEAR=3` | a random third of all classes and methods counts as used often, so their order changes |
| `TINYDROID_FAKTA=check` | what is stored about methods is compared with the DEX file |
| `TINYDROID_DEX=all` | all Java code is translated at once; `0`: none |
| `TINYDROID_SLICE=50` | time slices as short as that |
| `TINYDROID_ALONE=0` | a thread in a system service is protected from the others for so many microseconds, not for 3 ms. Together with short slices this shows what lacks a lock |
| `TINYDROID_SLOW=8` | every file takes 8 ms to open for the first time |
| `TINYDROID_STRICT_HEAP=1` | every block of native memory is checked when it is freed |

[architecture.md](architecture.md) explains what most of them are about.

## Trying something by hand

A development build takes a script, and shows no window then:

    target/quick/tinydroid app.apk --data /tmp/try --net \
        --script "until MainActivity 20000; idle 5000; shot /tmp/a.png; mem"

`--data` names the folder for apps and data, so that nothing gets into `storage`. Commands are separated by semicolons:

| Command | |
|---|---|
| `wait 1000` | let the device run for so many ms |
| `idle 5000` | until there is nothing to do, or so many ms |
| `until NAME 20000` | until a window with this in its name has been drawn, or so many ms |
| `tap X Y`, `swipe X Y X2 Y2 MS`, `text WORDS`, `key 4` | a finger and a keyboard; the numbers of keys are those of `KeyEvent`: 4 is Back, 3 is Home |
| `app org.example.app` | open another app that is installed |
| `shot FILE.png` | a picture of the screen |
| `views` | the tree of views |
| `mem` | what is in memory, by kind |
| `threads` | where every thread stands |
| `jank on`, `jank off NAME` | the work that each picture in between took |
| `gc`, `hist 30` | collect garbage; the classes with the most objects |
| `trim`, `short 15` | what Android tells an app when memory gets short |
| `fps 120`, `game on`, `rotate` | frame rate, game mode, the device held another way |

The coordinates are pixels of the device, 720x1280 unless `--size` says something else. `--log 2` shows everything that the app logs. `--trace class,call,exc,native,svc` shows what the runtime does: classes, calls, exceptions, native methods, system calls.

`tools/dev/coba.sh app.apk "SCRIPT"` does this with a new device each time and no network.

### ARM64 JNI on Intel macOS

Build the debug fixture with the Android SDK, `clang`, and `ld.lld` available
to `tests/apk.sh`. The APK can also be built on Linux. Verify the library is
present before running the Darwin smoke test:

    SYS=/path/to/image tests/apk.sh tests/hello-jni target/hello-jni.apk
    unzip -Z1 target/hello-jni.apk | grep -x lib/arm64-v8a/libhello.so
    tests/darwin-headless.sh target/x86_64-apple-darwin/quick/tinydroid \
        /path/to/image target/hello-jni.apk target/darwin-jni-smoke 'JNI OK: 42'

The expected text is read from the debug app's view tree only after it calls
its ARM64 JNI method. This smoke script passes `--no-jit` to keep the interpreter
gate independent of the ARM64 JIT enabled in normal Intel macOS builds. It also
checks that the saved PNG is not blank.

### Fault recovery probe on Intel macOS

    mkdir -p target
    clang -arch x86_64 -O2 -Wall -Wextra -Werror tests/darwin-fault.c -o target/darwin-fault-probe
    target/darwin-fault-probe

This standalone process verifies repeated recovery from reads and writes to a
guard page, checking both the fault address and the instruction pointer before
redirecting execution. It does not install a handler in Tinydroid or validate
recovery inside JIT-generated code.

### Interpreter memory fault recovery on Intel macOS

    cargo test -p tinydroid --target x86_64-apple-darwin --no-default-features os::fault::tests
    cargo test --profile quick -p tinydroid-core -p tinydroid \
        --target x86_64-apple-darwin --no-default-features

This test runs the ARM64 interpreter against an inaccessible guest instruction
page, checks the fault address and PC, then executes a readable instruction.
A subprocess performs an unrelated host read of the same inaccessible page
and must terminate with a hardware signal. The data test covers scalar and
vector instructions, a read across into a guard page, a write to a read-only
page, and normal unaligned transfers. The atomic test covers fault and retry
of scalar LDADD and 128-bit CASP on a read-only page. DEX JIT faults are not
covered. The core's `a64::fast::tests::video_colours` still checks identical
pixels, registers and iteration results on Darwin; its speed threshold is not
enforced because Darwin deliberately routes structure memory accesses away
from the shortcut that dereferences guest pointers outside the fault sites.

`os::fault::tests::guarded_buffers_survive_concurrent_protection_changes`
repeatedly changes the protection of a buffer's second page from another host
thread while guarded HLE/JNI buffer reads and writes span both pages. Each
transfer either completes or reports an inaccessible range without crashing
the host. This races repeated `munmap`/fixed-address remap of the second page, and checks that guarded transfers either succeed or report an inaccessible range without crashing the host. It does not promise all-or-nothing output writes if a mapping changes mid-copy.

### ARM64 JIT fault recovery on Intel macOS

    cargo test --profile quick -p tinydroid --target x86_64-apple-darwin \
        --no-default-features os::code:: -- --nocapture

The test maps executable memory through separate RW and RX aliases, checks that
RX writes and RW execution are rejected, and executes translated code. Fault
cases compare scalar and vector state and fault addresses with the interpreter,
including `ldr q0` and `str q0` crossing a page boundary; the cross-page store
must not commit its writable half. A child also confirms an unrelated host fault
still terminates with its hardware signal while the translated-code handler is
installed. `ldadd` and 128-bit `casp` use the interpreter fallback and do not
claim translated atomic fault recovery. The test verifies both fault with JIT
active, preserve guest state and retry after restoring write permission.
Native translated
atomic recovery is not covered by that test. Normal Intel macOS builds now enable the ARM64 JIT;
`--no-jit` keeps the interpreter path available and separately tested.

`os::code::unrelated_host_fault_with_both_jit_spaces` maps both Darwin JIT
code spaces with the signal handler installed, then confirms an unrelated host
read of a protected page still terminates in a hardware signal. This checks
that the DEX mapping does not widen ARM64 guest-fault recovery to host code.

The syscall fixture checks the guest pointers at the syscall boundary: a
buffer that crosses into a guard page must answer EFAULT and leave the
readable part untouched, for `read`, `readv` (both the iovec table and its
payload) and `getrandom`, and the same `readv` must succeed once the page is
readable again. It then does the same for the other pointers the kernel
implementation dereferences: structs it writes (`fstat`, `uname`,
`clock_gettime`, `getcwd`), descriptor arrays and event structures (`pipe`,
`socketpair`, `epoll_ctl`, `ppoll`), paths and message headers it reads
(`openat`, `prctl`, `sendmsg`, `recvmsg`, `sendmmsg`), words it reads or
writes in place (`futex`, `rt_sigaction`, `timer_create`, `sigaltstack`,
`nanosleep`), socket addresses, directory entries, links, terminal sizes,
`mincore`, `getcpu`, a clone tid word and a `process_vm_readv` destination.
Valid pointers for the same calls must keep working. Build it like the JNI
fixture, with `clang` and `ld.lld` available to `tests/apk.sh`:

    SYS=/path/to/image tests/apk.sh tests/darwin-syscall target/darwin-syscall.apk
    unzip -Z1 target/darwin-syscall.apk | grep -x lib/arm64-v8a/libbuffers.so
    tests/darwin-headless.sh target/x86_64-apple-darwin/quick/tinydroid \
        /path/to/image target/darwin-syscall.apk target/darwin-syscall-smoke \
        'Syscall EFAULT OK: 42'

Pointers outside the syscall boundary are not all validated yet: buffers an
app hands to HLE and JNI code. Darwin clear-tid uses a guarded store and its
read-only and unmapped-address cases are tested. Probes and copies still have
windows in which another guest thread can change a mapping.
On Intel macOS, NDK log tag/message/format strings and asset open/openDir paths
now use the guarded native-string reader; a bad pointer becomes a guest
`IllegalArgumentException`. NDK printf `%s` arguments are guarded too, including
precision-limited strings. Darwin's libc HLE string operations `memchr`,
`strlen`, `strnlen`, `strcmp`, `strncmp`, `strchr`, and `strrchr` now read
through guarded byte accesses; `memcpy`, `memmove`, `memset`, and `memcmp` use
staged guarded ranges. Optimized leaf dispatch is disabled for those matching
fast-path entries so these guarded HLE handlers are reached. Darwin also routes
`getentropy`, `arc4random_buf`, `posix_memalign` output, and abort-message strings
through guarded accesses. Property API pointers and several other libc/HLE
buffers are still under audit. The `__android_log_vprint`
AArch64 `va_list` header,
register-save areas, and stack arguments also use guarded reads; invalid data
becomes a guest `IllegalArgumentException`. Other HLE pointer arguments are
not covered. `AAsset_read` stages at most 1 MiB per call and uses a guarded
write for its output; an inaccessible destination returns `-1` and restores
the asset cursor. `ANativeWindow_lock`, `AndroidBitmap_getInfo`,
`AndroidBitmap_lockPixels`, and asset file-descriptor outputs also use guarded
writes on Darwin and return their existing failure value on an inaccessible
destination. These output paths share the write-helper fault coverage but do
not yet have a dedicated invalid-pointer APK fixture. Use trusted APKs during
this stage. The two-byte language and country inputs to `AConfiguration` are
also copied through the guard; inaccessible input becomes a guest
`IllegalArgumentException`. `AFontMatcher_match` copies its family string and
UTF-16 text buffer through guarded reads on Darwin, with invalid or oversized
buffers reported as guest exceptions. The structured `__android_log_*` message
callback also guards the struct fields and its tag/message strings. Font-match
length and camera-list output pointers in `parts.rs` use guarded scalar writes
on Darwin. ALooper poll result fields and the native callback stack frame also
use guarded writes; invalid guest destinations become guest exceptions.

On Intel macOS, the emulated fork/exec path also copies guest stack and
library-state bytes through guarded read/write sites. Invalid guest ranges
return the existing child-retry error instead of being dereferenced in Rust.
The direct boundary test is
`cargo test -p tinydroid-core --target x86_64-apple-darwin
a64::child::child_memory_rejects_invalid_guest_ranges -- --exact`; the
headless DEX, JNI, and syscall fixture smoke tests are recorded under
`target/darwin-current-smoke/`. This does not close the remaining HLE/JNI
pointer audit or all probe-to-use TOCTOU windows; the guarded JNI buffer race test covers only that transfer helper.

On return from an `ALooper` native callback, Darwin also reads the saved
callback frame through the guarded native-buffer reader. If native code has
invalidated or moved the stack frame, the runtime reports a guest
`IllegalArgumentException` rather than dereferencing it in the host.
NDK structure outputs use checked base-plus-offset arithmetic before each
guarded field write, so a near-`u64::MAX` guest pointer cannot wrap an output
field address back into low host memory.
On Darwin, `Bitmap.nativeCopyPixelsToBuffer` and
`Bitmap.nativeCopyPixelsFromBuffer` stage their byte copies through guarded
buffer helpers; an inaccessible direct `ByteBuffer` becomes a guest
`IllegalArgumentException` instead of a host fault.
`ImageDecoder.nCreate(ByteBuffer, ...)` uses the same staged guarded read on
Darwin, rejecting an inaccessible source before decoding.
The GLES `glGetActive*` ByteBuffer outputs are also written through the
guarded helper after the renderer returns its values.
ETC1 ByteBuffer inputs and outputs in `android.opengl.ETC1` are staged through
the same helper; malformed ranges and inaccessible memory fail before codec
loops touch the native pointer.

### DEX JIT on Intel macOS

Build a trace-enabled Darwin binary, then run the repeatable fixture check:

    cargo build --profile quick -p tinydroid --target x86_64-apple-darwin
    tests/darwin-dex-jit.sh target/x86_64-apple-darwin/quick/tinydroid \
        /path/to/image "$HOME/Library/Android/sdk/build-tools/36.0.0/d8" \
        target/darwin-dex-throw

The script compares `TINYDROID_DEX=0` with `TINYDROID_DEX=all` using separate
data directories. Normal Intel macOS builds enable DEX and ARM64 JIT when JIT
is on; `--no-jit` retains the interpreter gate.
Both runs must return 42 after catching divide-by-zero, null-array, bounds and
invalid-cast exceptions; the JIT run must also report translated methods. This
checks Java exception recovery/parity and executable mapping in use. It does
not install a DEX fault handler or convert an arbitrary host hardware signal
into a guest exception; an unrelated host fault must remain a host fault.
Verification output for this fixture is stored outside version control at the
supplied output path.

The raw fixture requires the development-only `--raw` option, so use this APK
fixture to repeat the interpreter/JIT parity check on the release binary:

    BT="$HOME/Library/Android/sdk/build-tools/36.0.0" \
    PF="$HOME/Library/Android/sdk/platforms/android-37.0/android.jar" \
        tests/darwin-apk.sh tests/darwin-dex-throw target/darwin-dex-throw.apk
    tests/darwin-dex-jit-apk.sh target/x86_64-apple-darwin/release/tinydroid \
        /path/to/image target/darwin-dex-throw.apk target/darwin-dex-throw-release

This checks the visible `Result: 42` and a non-empty 720×1280 screenshot in
both release runs. The DEX JIT run must report translated methods. The APK
fixture is debuggable so the runtime may inspect its UI; this does not change
the restriction on automating non-debuggable APKs.

## Adding a test

What an app can call belongs into `tests/suite`. A test is a name and a few lines, in the class whose subject fits best:

    s.test("a pipe that is closed", () -> {
        ParcelFileDescriptor[] p = ParcelFileDescriptor.createPipe();
        p[1].close();
        eq(new FileInputStream(p[0].getFileDescriptor()).read(), -1);
    });

Expect what a phone does, not what Tinydroid happens to do. If in doubt, read the sources of Android 11, or try it in the official emulator.

What can be checked without an app is a unit test in the same Rust file. What needs several starts, a crash or a full disk is a script in `tests/` with a small app of its own; `tests/apk.sh FOLDER OUT.apk` builds one from a manifest, `src/`, `res/` and C files in `jni/`, without Gradle.

A mistake that was repaired gets a test that fails without the repair.

## Windows and the browser

    cargo zigbuild --profile quick -p tinydroid --target x86_64-pc-windows-gnu
    tools/dev/winimage.sh
    tests/winsuite.sh

This is the suite with the Windows program under Wine. It takes ten times as long as on Linux. "where text may be cut" fails there, because Wine has no emoji font. `TINYDROID_STRICT=1` makes files behave as they do beside a virus scanner: busy at first, and not to be deleted while they are mapped.

On a real Windows, `Periksa.cmd` in the package tries all parts in two minutes, and `TINYDROID_PERIKSA=putar` only the part with a game that turns the screen. Wine is no replacement for that. Browsers, for example, do not run there; `tests/chrome-win` and `tests/webview2` are stand-ins that show whether we ask them for the right things.

The browser version has to compile after every change in `core/`:

    cargo build -p tinydroid-web --target wasm32-unknown-unknown --release

## Speed and memory

These print numbers. Run them alone, and compare them with an older program on the same computer. `BIN=` names another program, `SYS=` another image.

| Script | What it measures |
|---|---|
| `tests/umpan.sh [scene]` | a made-up feed in Views and in Compose: work for each picture, evenness, memory |
| `tests/video.sh [scene]` | feeds with videos: lost pictures, sound, memory |
| `tests/gambar.sh [kind]` | a list that moves while pictures are decoded |
| `tests/ramai.sh [scene]` | the main thread beside threads that are always busy |
| `tests/lambat.sh` | how long the main thread waits for slow files |
| `tests/sampah.sh` | pauses of the garbage collector with 5, 15 and 30 MB of objects |
| `tests/galeri.sh` | the media store with 2000 photos and 200 videos |
| `tests/neon.sh [what]` | video decoders that apps bring along, and whether their pictures are right |
| `tests/tabel.sh` | tables about classes |
| `tests/panas.sh` | the first touch after a start against the tenth |
| `tests/mulus.sh` | lists in our own apps and on the home screen: how many frames come late |
| `tests/memori.py`, `tests/mulai.py` | memory, start times and disk writes of many apps, and `tests/memori-banding.py`, which compares two versions |
| `tests/emulator.sh app.apk` | the same app in the emulator of Android Studio, for the table in [usage.md](usage.md#measurements); needs KVM and the Android SDK, and downloads 2 GB |
| `tools/limit.sh MB COMMAND` | whether something still runs with a hard limit that includes the pages of files; needs root and cgroup v1 |

The first lines of each script say which scenes there are and what the numbers mean.

For OpenGL without a graphics card, `TINYDROID_GL=gpu,direct,window,nodraw` leaves out the drawing and shows what everything else takes. `tools/gl/harness` runs our own renderer on scenes and recordings, and compares two versions of it.

Memory is what this project is about. A change that takes more of it needs a reason, and `python3 tests/memori.py` before and after belongs into the pull request if it touches the runtime.

## Finding out why

- Late pictures: build with `CARGO_PROFILE_QUICK_DEBUG=1`, run `tests/mulus.sh`, then `tools/dev/late.py` splits the time of each late picture into kinds such as packed pages, interpreted Java, classes and photos.
- Time in general: `TINYDROID_CPU=/tmp/cpu.txt` with the script commands `cpu on` and `cpu off`, then `tools/dev/cpusym.py`.
- Wrong results of translated Java: the variables in [architecture.md](architecture.md#the-translator) narrow it down to one instruction.
- Wrong results of translated ARM64: try `--no-jit`. If that helps, `jit/test.rs` compares single instructions and random programs.
- Class files: `tools/dev/dis.sh` disassembles a class of the image.

## Android's own tests

The compatibility tests of Android 11 (CTS) are the best description of what apps can expect.

    tools/dev/cts.sh daftar                                  # which modules there are
    tools/dev/cts.sh CtsUtilTestCases                        # run one
    tools/dev/cts.sh CtsTextTestCases 'android.text.cts.S*'  # only these classes
    tools/dev/cts.sh satu CtsUtilTestCases android.util.cts.LruCacheTest#testCacheSize

It fetches single modules out of Google's package, which has 4 GB. The results are in `target/cts/<module>`. With `OLD=<a copy of that from before a change>` it also says what is better or worse now.

Of about 9,700 tests in 25 modules that need no hardware, about 9,100 pass. What fails is mostly on the list in [roadmap.md](roadmap.md). Tests that need a second app, a telephone or a camera fail as well.

## Random use

    tests/jelajah.sh app-debug.apk 4 150 1

Four rounds of 150 random taps, swipes, words and keys, on one device. The last number is that of the first round, and a round with the same number does the same again. `MUTE=1` types nothing, for apps that ask for an account.

    python3 tests/lives.py app-debug.apk

The same person, who also goes home, comes back, turns the device, and is cut off in the middle. It prints what went wrong and how much a page differs after coming back; a sheet with all pictures is in `target/lives`.

`tools/dev/aplikasi.sh 1` (up to 6) fetches open-source apps to try.
