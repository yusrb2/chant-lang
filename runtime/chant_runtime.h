#ifndef CHANT_RUNTIME_H
#define CHANT_RUNTIME_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "chant_compat.h"

/* -------------------------------------------------------------------------
 * O(1) Bump / Arena Allocator (zero per-object free overhead)
 * Ideal for per-request CGI lifetimes (chs-fwww) and scratch JSON parsing.
 * ------------------------------------------------------------------------- */
typedef struct {
    unsigned char *buf;
    size_t cap;
    size_t offset;
    size_t high_water;
    bool owns_buf;
} ChantBumpArena;

static inline ChantBumpArena chant_bump_create(size_t capacity_bytes) {
    ChantBumpArena a;
    size_t cap_aligned = capacity_bytes > 0 ? chant_align_page(capacity_bytes) : 0u;
    a.buf = cap_aligned > 0 ? (unsigned char *)chant_page_alloc(cap_aligned) : NULL;
    a.cap = (a.buf != NULL) ? cap_aligned : 0u;
    a.offset = 0u;
    a.high_water = 0u;
    a.owns_buf = (a.buf != NULL);
    if (a.buf != NULL) {
        CHANT_ASAN_POISON(a.buf, a.cap);
    }
    return a;
}

static inline void chant_bump_init_stack(ChantBumpArena *arena, void *buf, size_t capacity_bytes) {
    if (CHANT_UNLIKELY(!arena)) return;
    arena->buf = (unsigned char *)buf;
    arena->cap = buf ? capacity_bytes : 0u;
    arena->offset = 0u;
    arena->high_water = 0u;
    arena->owns_buf = false;
}

static inline void *chant_bump_alloc(ChantBumpArena *arena, size_t size, size_t align) {
    if (CHANT_UNLIKELY(!arena || !arena->buf || align == 0 || (align & (align - 1)) != 0)) {
        return NULL;
    }
    uintptr_t base = (uintptr_t)arena->buf + arena->offset;
    uintptr_t aligned = (base + (align - 1)) & ~(uintptr_t)(align - 1);
    size_t pad = (size_t)(aligned - base);
#if CHANT_HAS_ASAN
    size_t total_need = size + 16u;
#else
    size_t total_need = size;
#endif
    if (CHANT_UNLIKELY(pad > arena->cap - arena->offset || total_need > arena->cap - arena->offset - pad)) {
        return NULL;
    }
    arena->offset += pad + total_need;
    if (arena->offset > arena->high_water) {
        arena->high_water = arena->offset;
    }
    if (arena->owns_buf) {
        CHANT_ASAN_UNPOISON((void *)aligned, size);
    }
    return (void *)aligned;
}

static inline void chant_bump_trim(ChantBumpArena *arena) {
    if (CHANT_UNLIKELY(!arena || !arena->owns_buf || !arena->buf)) return;
    size_t used_end = chant_align_page(arena->offset);
    if (arena->high_water > used_end && used_end < arena->cap) {
        size_t trim_end = chant_align_page(arena->high_water);
        if (trim_end > arena->cap) trim_end = arena->cap;
        if (trim_end > used_end) {
            chant_page_trim(arena->buf + used_end, trim_end - used_end);
        }
    }
    arena->high_water = arena->offset;
}

static inline void chant_bump_reset(ChantBumpArena *arena) {
    if (CHANT_LIKELY(arena != NULL)) {
        if (arena->owns_buf && arena->buf && arena->offset > 0u) {
            CHANT_ASAN_POISON(arena->buf, arena->offset);
        }
        arena->offset = 0u;
        if (arena->high_water >= 65536u) {
            chant_bump_trim(arena);
        }
    }
}

static inline void chant_bump_destroy(ChantBumpArena *arena) {
    if (CHANT_UNLIKELY(!arena)) return;
    if (arena->owns_buf && arena->buf) {
        CHANT_ASAN_UNPOISON(arena->buf, arena->cap);
        chant_page_free(arena->buf, arena->cap);
    }
    arena->buf = NULL;
    arena->cap = 0u;
    arena->offset = 0u;
    arena->high_water = 0u;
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

/* -------------------------------------------------------------------------
 * Thin Stack BufWriter (4096 bytes, zero stdio, zero heap allocation)
 * ------------------------------------------------------------------------- */
#define CHANT_BUF_WRITER_CAP 4096u

typedef struct {
    int fd;
    size_t pos;
    unsigned char buf[CHANT_BUF_WRITER_CAP];
} ChantBufWriter;

static inline void chant_buf_writer_init(ChantBufWriter *w, int fd) {
    if (CHANT_UNLIKELY(!w)) return;
    w->fd = fd;
    w->pos = 0u;
}

static inline bool chant_buf_writer_flush(ChantBufWriter *w) {
    if (CHANT_UNLIKELY(!w)) return false;
    if (w->pos > 0u) {
        chant_write_fd(w->fd, w->buf, w->pos);
        w->pos = 0u;
    }
    return true;
}

static inline bool chant_buf_writer_write(
    ChantBufWriter * CHANT_RESTRICT w, const void * CHANT_RESTRICT data, size_t len
) {
    if (CHANT_UNLIKELY(!w || (!data && len > 0u))) return false;
    if (len == 0u) return true;
    if (w->pos + len > CHANT_BUF_WRITER_CAP) {
        if (!chant_buf_writer_flush(w)) return false;
    }
    if (len >= CHANT_BUF_WRITER_CAP) {
        chant_write_fd(w->fd, data, len);
        return true;
    }
    memcpy(w->buf + w->pos, data, len);
    w->pos += len;
    return true;
}

#endif /* CHANT_RUNTIME_H */
