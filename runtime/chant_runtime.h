#ifndef CHANT_RUNTIME_H
#define CHANT_RUNTIME_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if defined(__GNUC__) || defined(__clang__)
#define CHANT_LIKELY(x) __builtin_expect(!!(x), 1)
#define CHANT_UNLIKELY(x) __builtin_expect(!!(x), 0)
#define CHANT_COLD __attribute__((cold))
#define CHANT_ALIGNED(n) __attribute__((aligned(n)))
#define CHANT_PACKED __attribute__((packed))
#else
#define CHANT_LIKELY(x) (x)
#define CHANT_UNLIKELY(x) (x)
#define CHANT_COLD
#define CHANT_ALIGNED(n)
#define CHANT_PACKED
#endif

#if defined(__STDC_VERSION__) && __STDC_VERSION__ >= 199901L
#define CHANT_RESTRICT restrict
#elif defined(__GNUC__) || defined(__clang__)
#define CHANT_RESTRICT __restrict__
#else
#define CHANT_RESTRICT
#endif

/* -------------------------------------------------------------------------
 * O(1) Bump / Arena Allocator (zero per-object free overhead)
 * Ideal for per-request CGI lifetimes (chs-fwww) and scratch JSON parsing.
 * ------------------------------------------------------------------------- */
typedef struct {
    unsigned char *buf;
    size_t cap;
    size_t offset;
    bool owns_buf;
} ChantBumpArena;

static inline ChantBumpArena chant_bump_create(size_t capacity_bytes) {
    ChantBumpArena a;
    a.buf = capacity_bytes > 0 ? (unsigned char *)malloc(capacity_bytes) : NULL;
    a.cap = (a.buf != NULL) ? capacity_bytes : 0u;
    a.offset = 0u;
    a.owns_buf = (a.buf != NULL);
    return a;
}

static inline void chant_bump_init_stack(ChantBumpArena *arena, void *buf, size_t capacity_bytes) {
    if (CHANT_UNLIKELY(!arena)) return;
    arena->buf = (unsigned char *)buf;
    arena->cap = buf ? capacity_bytes : 0u;
    arena->offset = 0u;
    arena->owns_buf = false;
}

static inline void *chant_bump_alloc(ChantBumpArena *arena, size_t size, size_t align) {
    if (CHANT_UNLIKELY(!arena || !arena->buf || align == 0 || (align & (align - 1)) != 0)) {
        return NULL;
    }
    uintptr_t base = (uintptr_t)arena->buf + arena->offset;
    uintptr_t aligned = (base + (align - 1)) & ~(uintptr_t)(align - 1);
    size_t pad = (size_t)(aligned - base);
    if (CHANT_UNLIKELY(pad > arena->cap - arena->offset || size > arena->cap - arena->offset - pad)) {
        return NULL;
    }
    arena->offset += pad + size;
    return (void *)aligned;
}

static inline void chant_bump_reset(ChantBumpArena *arena) {
    if (CHANT_LIKELY(arena != NULL)) {
        arena->offset = 0u;
    }
}

static inline void chant_bump_destroy(ChantBumpArena *arena) {
    if (CHANT_UNLIKELY(!arena)) return;
    if (arena->owns_buf && arena->buf) {
        free(arena->buf);
    }
    arena->buf = NULL;
    arena->cap = 0u;
    arena->offset = 0u;
    arena->owns_buf = false;
}

/* -------------------------------------------------------------------------
 * Optional Small-String Stack Buffer (<= 23 bytes inline, 24 bytes total)
 * Preserves ChantSlice (ptr + len) ABI untouched.
 * ------------------------------------------------------------------------- */
#define CHANT_SHORT_STR_CAP 23u

typedef struct {
    char data[CHANT_SHORT_STR_CAP + 1u];
    uint8_t len;
} ChantShortStr;

static inline bool chant_short_str_from(
    const char * CHANT_RESTRICT s, size_t len, ChantShortStr * CHANT_RESTRICT out
) {
    if (CHANT_UNLIKELY(!out || (!s && len > 0) || len > CHANT_SHORT_STR_CAP)) {
        return false;
    }
    if (len > 0) {
        memcpy(out->data, s, len);
    }
    out->data[len] = '\0';
    out->len = (uint8_t)len;
    return true;
}

static inline const char *chant_short_str_cstr(const ChantShortStr *s) {
    return (s && s->len <= CHANT_SHORT_STR_CAP) ? s->data : "";
}

#endif /* CHANT_RUNTIME_H */
