#ifndef CHANT_COMPAT_H
#define CHANT_COMPAT_H

#include <limits.h>
#include <stdint.h>

#if defined(__GNUC__) || defined(__clang__)
#define CHANT_UNUSED __attribute__((unused))
#define CHANT_LIKELY(x) __builtin_expect(!!(x), 1)
#define CHANT_UNLIKELY(x) __builtin_expect(!!(x), 0)
#define CHANT_COLD __attribute__((cold, noinline))
#define CHANT_ALWAYS_INLINE __attribute__((always_inline)) inline
#define CHANT_NOINLINE __attribute__((noinline))
#define CHANT_ALIGNED(n) __attribute__((aligned(n)))
#define CHANT_PACKED __attribute__((packed))
#elif defined(_MSC_VER)
#define CHANT_UNUSED
#define CHANT_LIKELY(x) (x)
#define CHANT_UNLIKELY(x) (x)
#define CHANT_COLD
#define CHANT_ALWAYS_INLINE __forceinline
#define CHANT_NOINLINE __declspec(noinline)
#define CHANT_ALIGNED(n) __declspec(align(n))
#define CHANT_PACKED
#else
#define CHANT_UNUSED
#define CHANT_LIKELY(x) (x)
#define CHANT_UNLIKELY(x) (x)
#define CHANT_COLD
#define CHANT_ALWAYS_INLINE inline
#define CHANT_NOINLINE
#if defined(__STDC_VERSION__) && __STDC_VERSION__ >= 201112L
#define CHANT_ALIGNED(n) _Alignas(n)
#else
#define CHANT_ALIGNED(n)
#endif
#define CHANT_PACKED
#endif

#if defined(__STDC_VERSION__) && __STDC_VERSION__ >= 199901L
#define CHANT_RESTRICT restrict
#elif defined(__GNUC__) || defined(__clang__)
#define CHANT_RESTRICT __restrict__
#elif defined(_MSC_VER)
#define CHANT_RESTRICT __restrict
#else
#define CHANT_RESTRICT
#endif

/* Cross-platform socket & POSIX/Win32 portability layer */
#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <winsock2.h>
#include <ws2tcpip.h>
typedef SOCKET chant_socket_t;
#define CHANT_INVALID_SOCKET INVALID_SOCKET
#define chant_socket_close(s) closesocket(s)
static CHANT_ALWAYS_INLINE int chant_net_init(void) {
    WSADATA wsa;
    return WSAStartup(MAKEWORD(2, 2), &wsa);
}
static CHANT_ALWAYS_INLINE void chant_net_cleanup(void) {
    WSACleanup();
}
#else
#include <unistd.h>
typedef int chant_socket_t;
#define CHANT_INVALID_SOCKET (-1)
#define chant_socket_close(s) close(s)
static CHANT_ALWAYS_INLINE int chant_net_init(void) {
    return 0;
}
static CHANT_ALWAYS_INLINE void chant_net_cleanup(void) {
}
#endif

#if defined(__GNUC__) || defined(__clang__)
#define CHANT_ADD_OVERFLOW(a, b, out) __builtin_add_overflow((a), (b), (out))
#define CHANT_SUB_OVERFLOW(a, b, out) __builtin_sub_overflow((a), (b), (out))
#define CHANT_MUL_OVERFLOW(a, b, out) __builtin_mul_overflow((a), (b), (out))
#else
static inline int chant_c11_add_overflow(long long a, long long b, long long *out) {
    if ((b > 0 && a > INT64_MAX - b) || (b < 0 && a < INT64_MIN - b)) return 1;
    *out = a + b;
    return 0;
}
static inline int chant_c11_sub_overflow(long long a, long long b, long long *out) {
    if ((b < 0 && a > INT64_MAX + b) || (b > 0 && a < INT64_MIN + b)) return 1;
    *out = a - b;
    return 0;
}
static inline int chant_c11_mul_overflow(long long a, long long b, long long *out) {
    if (a != 0 && b != 0 && (a > INT64_MAX / b || a < INT64_MIN / b)) return 1;
    *out = a * b;
    return 0;
}
#define CHANT_ADD_OVERFLOW(a, b, out) chant_c11_add_overflow((a), (b), (out))
#define CHANT_SUB_OVERFLOW(a, b, out) chant_c11_sub_overflow((a), (b), (out))
#define CHANT_MUL_OVERFLOW(a, b, out) chant_c11_mul_overflow((a), (b), (out))
#endif

#if defined(__GNUC__) || defined(__clang__)
#define CHANT_BLACK_BOX(x) __asm__ volatile("" : "+m"(x) : : "memory")
#else
#define CHANT_BLACK_BOX(x) do { volatile unsigned char _chant_bb = *(volatile unsigned char *)&(x); (void)_chant_bb; } while (0)
#endif

/* ASan manual memory poisoning & redzones (0-byte overhead when ASan is inactive) */
#if defined(__SANITIZE_ADDRESS__)
#define CHANT_HAS_ASAN 1
#elif defined(__has_feature)
#if __has_feature(address_sanitizer)
#define CHANT_HAS_ASAN 1
#else
#define CHANT_HAS_ASAN 0
#endif
#else
#define CHANT_HAS_ASAN 0
#endif

#if CHANT_HAS_ASAN
#include <sanitizer/asan_interface.h>
#define CHANT_ASAN_POISON(addr, size) ASAN_POISON_MEMORY_REGION((addr), (size))
#define CHANT_ASAN_UNPOISON(addr, size) ASAN_UNPOISON_MEMORY_REGION((addr), (size))
#else
#define CHANT_ASAN_POISON(addr, size) ((void)0)
#define CHANT_ASAN_UNPOISON(addr, size) ((void)0)
#endif

/* Direct OS page allocation & unbuffered fd I/O (bypasses stdio/glibc heap) */
#ifndef CHANT_PAGE_SIZE
#define CHANT_PAGE_SIZE 4096u
#endif

#ifdef _WIN32
#include <windows.h>
static CHANT_ALWAYS_INLINE void chant_write_fd(int fd, const void *buf, size_t len) {
    HANDLE h = GetStdHandle(fd == 2 ? STD_ERROR_HANDLE : STD_OUTPUT_HANDLE);
    if (h != INVALID_HANDLE_VALUE && h != NULL && len > 0) {
        DWORD written = 0;
        WriteFile(h, buf, (DWORD)len, &written, NULL);
    }
}
static CHANT_ALWAYS_INLINE size_t chant_align_page(size_t sz) {
    return (sz + (CHANT_PAGE_SIZE - 1u)) & ~(size_t)(CHANT_PAGE_SIZE - 1u);
}
static CHANT_ALWAYS_INLINE void *chant_page_alloc(size_t cap_aligned) {
    return VirtualAlloc(NULL, cap_aligned, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
}
static CHANT_ALWAYS_INLINE void chant_page_free(void *ptr, size_t cap_aligned) {
    (void)cap_aligned;
    if (ptr) VirtualFree(ptr, 0, MEM_RELEASE);
}
static CHANT_ALWAYS_INLINE void chant_page_trim(void *ptr, size_t len) {
    if (ptr && len >= CHANT_PAGE_SIZE) {
        VirtualAlloc(ptr, len, MEM_RESET, PAGE_READWRITE);
    }
}
#else
#include <sys/mman.h>
#include <unistd.h>
static CHANT_UNUSED void chant_write_fd(int fd, const void *buf, size_t len) {
    const unsigned char *p = (const unsigned char *)buf;
    size_t rem = len;
    while (rem > 0) {
        ssize_t n = write(fd, p, rem);
        if (n <= 0) break;
        p += (size_t)n;
        rem -= (size_t)n;
    }
}
static CHANT_ALWAYS_INLINE size_t chant_align_page(size_t sz) {
    return (sz + (CHANT_PAGE_SIZE - 1u)) & ~(size_t)(CHANT_PAGE_SIZE - 1u);
}
static CHANT_ALWAYS_INLINE void *chant_page_alloc(size_t cap_aligned) {
    void *p = mmap(NULL, cap_aligned, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    return (p == MAP_FAILED) ? NULL : p;
}
static CHANT_ALWAYS_INLINE void chant_page_free(void *ptr, size_t cap_aligned) {
    if (ptr && cap_aligned > 0) munmap(ptr, cap_aligned);
}
static CHANT_ALWAYS_INLINE void chant_page_trim(void *ptr, size_t len) {
#if defined(MADV_DONTNEED)
    if (ptr && len >= CHANT_PAGE_SIZE) {
        (void)madvise(ptr, len, MADV_DONTNEED);
    }
#elif defined(POSIX_MADV_DONTNEED)
    if (ptr && len >= CHANT_PAGE_SIZE) {
        (void)posix_madvise(ptr, len, POSIX_MADV_DONTNEED);
    }
#else
    (void)ptr;
    (void)len;
#endif
}
#endif

#endif /* CHANT_COMPAT_H */
