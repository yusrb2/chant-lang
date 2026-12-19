#ifndef CHANT_COMPAT_H
#define CHANT_COMPAT_H

#include <limits.h>
#include <stdint.h>

#if defined(__GNUC__) || defined(__clang__)
#define CHANT_UNUSED __attribute__((unused))
#define CHANT_LIKELY(x) __builtin_expect(!!(x), 1)
#define CHANT_UNLIKELY(x) __builtin_expect(!!(x), 0)
#define CHANT_COLD __attribute__((cold))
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

#endif /* CHANT_COMPAT_H */
