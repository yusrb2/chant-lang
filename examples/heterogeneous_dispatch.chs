# heterogeneous_dispatch.chs — Idiomatic heterogeneous collections in Chant without vtables.
# Pattern 1 (Recommended): Closed `enum` tagged dispatch for static inlining & exhaustiveness.
# Pattern 2 (Dynamic extension): Explicit C function-pointer struct at the C FFI boundary.

#[derive(Debug, Eq, Clone)]
enum MiddlewareKind:
    AUTH
    RATE_LIMIT
    LOGGER

task apply_auth(req_id: TEXT) -> TEXT:
    return "[req_id]:auth_ok"

task apply_rate_limit(req_id: TEXT) -> TEXT:
    return "[req_id]:rate_ok"

task apply_logger(req_id: TEXT) -> TEXT:
    return "[req_id]:logged"

task run_middleware(kind: MiddlewareKind, req_id: TEXT) -> TEXT:
    match [kind]:
        MiddlewareKind.AUTH -> return call apply_auth([req_id])
        MiddlewareKind.RATE_LIMIT -> return call apply_rate_limit([req_id])
        MiddlewareKind.LOGGER -> return call apply_logger([req_id])

mut state: "req#1"
state = call run_middleware(MiddlewareKind.AUTH, [state])
state = call run_middleware(MiddlewareKind.RATE_LIMIT, [state])
state = call run_middleware(MiddlewareKind.LOGGER, [state])
show "[state]"

test "closed enum dispatch over heterogeneous middleware chain":
    assert_eq(call run_middleware(MiddlewareKind.AUTH, "r1"), "r1:auth_ok")
    assert_eq(call run_middleware(MiddlewareKind.RATE_LIMIT, "r1"), "r1:rate_ok")
    assert_eq(call run_middleware(MiddlewareKind.LOGGER, "r1"), "r1:logged")
