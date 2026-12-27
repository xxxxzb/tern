#include "remote.h"
#include <pthread.h>
#include <string.h>

static pthread_mutex_t scanner_lock = PTHREAD_MUTEX_INITIALIZER;
static napi_threadsafe_function scanner;

static bool request_scan(void) {
    pthread_mutex_lock(&scanner_lock);
    bool queued = scanner && napi_call_threadsafe_function(scanner, NULL, napi_tsfn_nonblocking) == napi_ok;
    pthread_mutex_unlock(&scanner_lock);
    return queued;
}

void release_scanner(void) {
    pthread_mutex_lock(&scanner_lock);
    napi_threadsafe_function previous = scanner;
    scanner = NULL;
    pthread_mutex_unlock(&scanner_lock);
    if (previous) {
        stencil_ohos_set_scanner(NULL);
        napi_release_threadsafe_function(previous, napi_tsfn_abort);
    }
}

static napi_value set_scanner(napi_env env, napi_callback_info info) {
    napi_value callback, name;
    size_t argc = 1;
    napi_threadsafe_function handler;
    if (napi_get_cb_info(env, info, &argc, &callback, NULL, NULL) != napi_ok || argc != 1 ||
        napi_create_string_utf8(env, "Tern scanner", NAPI_AUTO_LENGTH, &name) != napi_ok ||
        napi_create_threadsafe_function(env, callback, NULL, name, 1, 1, NULL, NULL, NULL, NULL,
                                        &handler) != napi_ok) {
        napi_throw_error(env, NULL, "Cannot bind the QR scanner");
        return NULL;
    }
    release_scanner();
    pthread_mutex_lock(&scanner_lock);
    scanner = handler;
    pthread_mutex_unlock(&scanner_lock);
    stencil_ohos_set_scanner(request_scan);
    return NULL;
}

static napi_value open_url(napi_env env, napi_callback_info info) {
    napi_value arg;
    size_t argc = 1, len, written;
    char url[1025];
    napi_value result;
    bool accepted = false;
    if (napi_get_cb_info(env, info, &argc, &arg, NULL, NULL) == napi_ok && argc == 1 &&
        napi_get_value_string_utf8(env, arg, NULL, 0, &len) == napi_ok &&
        len < sizeof(url) &&
        napi_get_value_string_utf8(env, arg, url, sizeof(url), &written) == napi_ok &&
        written == len && !memchr(url, '\0', len)) {
        accepted = stencil_ohos_open_url(url);
    }
    return napi_get_boolean(env, accepted, &result) == napi_ok ? result : NULL;
}

static napi_value network_changed(napi_env env, napi_callback_info info) {
    napi_value arg;
    size_t argc = 1;
    bool available;
    if (napi_get_cb_info(env, info, &argc, &arg, NULL, NULL) == napi_ok && argc == 1 &&
        napi_get_value_bool(env, arg, &available) == napi_ok) {
        tern_ohos_network_changed(available);
    }
    return NULL;
}

bool register_remote(napi_env env, napi_value exports) {
    const napi_property_descriptor methods[] = {
        { .utf8name = "setScanner", .method = set_scanner },
        { .utf8name = "openUrl", .method = open_url },
        { .utf8name = "networkChanged", .method = network_changed },
    };
    return napi_define_properties(env, exports, sizeof(methods) / sizeof(methods[0]), methods) == napi_ok;
}
