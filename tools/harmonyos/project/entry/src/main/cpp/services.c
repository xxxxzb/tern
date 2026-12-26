#include "tern.h"
#include "services.h"
#include <errno.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    napi_threadsafe_function queue;
    napi_env env;
} Binding;

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static Binding *active;

typedef struct {
    uint64_t id;
    char *op;
    size_t count;
    char *args[];
} Request;

static void release(Request *request) {
    free(request->op);
    for (size_t i = 0; i < request->count; ++i) {
        free(request->args[i]);
    }
    free(request);
}

static bool dispatch(const char *op, const char *const *args, size_t count) {
    Request *request = calloc(1, sizeof(Request) + count * sizeof(char *));
    if (!request) {
        return false;
    }
    request->op = strdup(op);
    if (!request->op) {
        release(request);
        return false;
    }
    if (count && (!strcmp(op, "pick") || !strcmp(op, "edit") ||
                  !strcmp(op, "message") || !strcmp(op, "camera"))) {
        request->id = strtoull(args[0], NULL, 10);
    }
    for (size_t i = 0; i < count; ++i) {
        request->args[i] = strdup(args[i]);
        if (!request->args[i]) {
            release(request);
            return false;
        }
        request->count++;
    }
    pthread_mutex_lock(&lock);
    bool sent = active && napi_call_threadsafe_function(active->queue, request, napi_tsfn_nonblocking) == napi_ok;
    pthread_mutex_unlock(&lock);
    if (!sent) {
        release(request);
    }
    return sent;
}

static bool invoke(napi_env env, napi_value callback, const Request *request) {
    napi_value self, args[2], value;
    if (napi_get_undefined(env, &self) != napi_ok ||
        napi_create_string_utf8(env, request->op, NAPI_AUTO_LENGTH, &args[0]) != napi_ok ||
        napi_create_array_with_length(env, request->count, &args[1]) != napi_ok) {
        return false;
    }
    for (size_t i = 0; i < request->count; ++i) {
        if (napi_create_string_utf8(env, request->args[i], NAPI_AUTO_LENGTH, &value) != napi_ok ||
            napi_set_element(env, args[1], i, value) != napi_ok) {
            return false;
        }
    }
    napi_status status = napi_call_function(env, self, callback, 2, args, NULL);
    if (status == napi_pending_exception) {
        napi_get_and_clear_last_exception(env, &value);
    }
    return status == napi_ok;
}

static void deliver(napi_env env, napi_value callback, void *context, void *data) {
    Request *request = data;
    pthread_mutex_lock(&lock);
    bool current = active && active == context;
    pthread_mutex_unlock(&lock);
    if (current && (!request->id || stencil_ohos_pending(request->id))) {
        bool delivered = env && callback && invoke(env, callback, request);
        if (!delivered && request->id) {
            stencil_ohos_cancel(request->id);
        }
    }
    release(request);
}

static void finalize(napi_env env, void *data, void *hint) {
    (void)env;
    (void)hint;
    pthread_mutex_lock(&lock);
    bool current = active == data;
    if (current) {
        active = NULL;
    }
    pthread_mutex_unlock(&lock);
    if (current) {
        stencil_ohos_bind(NULL);
    }
    free(data);
}

static void replace(napi_env env, Binding *next) {
    pthread_mutex_lock(&lock);
    if (!next && (!active || active->env != env)) {
        pthread_mutex_unlock(&lock);
        return;
    }
    napi_threadsafe_function previous = active ? active->queue : NULL;
    active = NULL;
    pthread_mutex_unlock(&lock);
    // Rust may call back into dispatch while cancelling the previous page.
    stencil_ohos_bind(next ? dispatch : NULL);
    if (previous) {
        napi_release_threadsafe_function(previous, napi_tsfn_abort);
    }
    pthread_mutex_lock(&lock);
    active = next;
    pthread_mutex_unlock(&lock);
}

bool bind_services(napi_env env, napi_value callback) {
    napi_value name;
    Binding *next = calloc(1, sizeof(*next));
    if (!next || napi_create_string_utf8(env, "Tern.services", NAPI_AUTO_LENGTH, &name) != napi_ok ||
        napi_create_threadsafe_function(env, callback, NULL, name, 64, 1, next, finalize, next,
                                        deliver, &next->queue) != napi_ok) {
        free(next);
        return false;
    }
    next->env = env;
    replace(env, next);
    return true;
}

napi_value unbind_services(napi_env env, napi_callback_info info) {
    (void)info;
    replace(env, NULL);
    return NULL;
}

static bool read_id(napi_env env, napi_value arg, uint64_t *id) {
    char text[24], *end;
    size_t size;
    if (napi_get_value_string_utf8(env, arg, text, sizeof(text), &size) != napi_ok ||
        size == 0 || size > 20 || text[0] == '0' || strspn(text, "0123456789") != size) {
        return false;
    }
    errno = 0;
    *id = strtoull(text, &end, 10);
    return errno != ERANGE && end == text + size;
}

napi_value camera_answered(napi_env env, napi_callback_info info) {
    napi_value args[2];
    size_t count = 2;
    uint64_t id;
    bool granted = false;
    if (napi_get_cb_info(env, info, &count, args, NULL, NULL) == napi_ok && count >= 1 &&
        read_id(env, args[0], &id)) {
        bool valid = count == 2 && napi_get_value_bool(env, args[1], &granted) == napi_ok;
        stencil_ohos_camera_reply(id, valid && granted);
    }
    return NULL;
}

napi_value answered(napi_env env, napi_callback_info info) {
    napi_value args[2];
    size_t count = 2;
    uint64_t id;
    int32_t index;
    void *edit = NULL;
    if (napi_get_cb_info(env, info, &count, args, NULL, &edit) == napi_ok && count >= 1 &&
        read_id(env, args[0], &id)) {
        if (count != 2 || napi_get_value_int32(env, args[1], &index) != napi_ok) {
            index = -1;
        }
        (edit ? stencil_ohos_edit : stencil_ohos_answer)(id, index);
    }
    return NULL;
}

napi_value picked(napi_env env, napi_callback_info info) {
    napi_value args[3], value;
    size_t argc = 3;
    uint64_t id;
    if (napi_get_cb_info(env, info, &argc, args, NULL, NULL) != napi_ok ||
        argc == 0 || !read_id(env, args[0], &id)) {
        return NULL;
    }
    const char *names[100];
    int32_t fds[100];
    uint32_t count, other;
    char (*storage)[1024] = NULL;
    if (argc != 3 || napi_get_array_length(env, args[1], &count) != napi_ok || count > 100 ||
        napi_get_array_length(env, args[2], &other) != napi_ok || count != other ||
        !(storage = calloc(count, sizeof(*storage)))) {
        count = 0;
    }
    for (uint32_t i = 0; i < count; ++i) {
        size_t len;
        if (napi_get_element(env, args[1], i, &value) != napi_ok ||
            napi_get_value_string_utf8(env, value, NULL, 0, &len) != napi_ok || len >= sizeof(*storage) ||
            napi_get_value_string_utf8(env, value, storage[i], sizeof(*storage), &len) != napi_ok ||
            napi_get_element(env, args[2], i, &value) != napi_ok ||
            napi_get_value_int32(env, value, &fds[i]) != napi_ok || fds[i] < 0) {
            count = 0;
            break;
        }
        names[i] = storage[i];
    }
    stencil_ohos_picked(id, names, fds, count);
    free(storage);
    return NULL;
}
