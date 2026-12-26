#include "tern.h"
#include "accessibility.h"
#include "services.h"
#include <ace/xcomponent/native_interface_xcomponent.h>
#include <limits.h>
#include <napi/native_api.h>

static void surface_created(OH_NativeXComponent *component, void *window) {
    uint64_t width, height;
    if (OH_NativeXComponent_GetXComponentSize(component, window, &width, &height) == 0) {
        stencil_ohos_surface_created(window, width, height);
        ArkUI_AccessibilityProvider *provider = NULL;
        int status = OH_NativeXComponent_GetNativeAccessibilityProvider(component, &provider);
        accessibility_attach(component, window, status == 0 ? provider : NULL);
    }
}

static void surface_changed(OH_NativeXComponent *component, void *window) {
    uint64_t width, height;
    if (OH_NativeXComponent_GetXComponentSize(component, window, &width, &height) == 0) {
        stencil_ohos_surface_changed(window, width, height);
    }
}

static void surface_destroyed(OH_NativeXComponent *component, void *window) {
    accessibility_detach(component, window);
    stencil_ohos_surface_destroyed(window);
}

static void touch(OH_NativeXComponent *component, void *window) {
    OH_NativeXComponent_TouchEvent event;
    if (OH_NativeXComponent_GetTouchEvent(component, window, &event) != 0 ||
        event.type == OH_NATIVEXCOMPONENT_UNKNOWN) {
        return;
    }
    TouchPoint points[OH_NATIVE_XCOMPONENT_MAX_TOUCH_POINTS_NUMBER] = {
        {event.id, event.x, event.y}
    };
    size_t count = 1;
    if (event.type == OH_NATIVEXCOMPONENT_MOVE) {
        for (uint32_t i = 0; i < event.numPoints && count < OH_NATIVE_XCOMPONENT_MAX_TOUCH_POINTS_NUMBER; ++i) {
            const OH_NativeXComponent_TouchPoint *point = &event.touchPoints[i];
            if (point->id != event.id && point->isPressed) {
                points[count++] = (TouchPoint){point->id, point->x, point->y};
            }
        }
    }
    stencil_ohos_touch(window, event.type, points, count, event.timeStamp);
}

static napi_value key(napi_env env, napi_callback_info info) {
    napi_value args[7], result;
    size_t argc = 7;
    int32_t device, code;
    uint32_t modifiers, unicode;
    bool down, caps, num;
    if (napi_get_cb_info(env, info, &argc, args, NULL, NULL) != napi_ok || argc != 7 ||
        napi_get_value_int32(env, args[0], &device) != napi_ok ||
        napi_get_value_int32(env, args[1], &code) != napi_ok ||
        napi_get_value_bool(env, args[2], &down) != napi_ok ||
        napi_get_value_uint32(env, args[3], &modifiers) != napi_ok ||
        napi_get_value_uint32(env, args[4], &unicode) != napi_ok ||
        napi_get_value_bool(env, args[5], &caps) != napi_ok ||
        napi_get_value_bool(env, args[6], &num) != napi_ok) {
        napi_throw_type_error(env, NULL, "Expected a hardware key event");
        return NULL;
    }
    napi_get_boolean(env, stencil_ohos_key(device, code, down, modifiers, unicode, caps, num), &result);
    return result;
}

static napi_value keyboard(napi_env env, napi_callback_info info) {
    napi_value args[8];
    size_t argc = 8;
    uint32_t start, end, duration;
    int32_t curve;
    double p[4];
    if (napi_get_cb_info(env, info, &argc, args, NULL, NULL) != napi_ok || argc != 8 ||
        napi_get_value_uint32(env, args[0], &start) != napi_ok ||
        napi_get_value_uint32(env, args[1], &end) != napi_ok ||
        napi_get_value_uint32(env, args[2], &duration) != napi_ok ||
        napi_get_value_int32(env, args[3], &curve) != napi_ok) {
        napi_throw_type_error(env, NULL, "Expected a keyboard transition");
        return NULL;
    }
    for (size_t i = 0; i < 4; ++i) {
        if (napi_get_value_double(env, args[4 + i], &p[i]) != napi_ok) {
            napi_throw_type_error(env, NULL, "Expected keyboard curve parameters");
            return NULL;
        }
    }
    stencil_ohos_keyboard(start, end, duration, curve, p[0], p[1], p[2], p[3]);
    return NULL;
}

static napi_value keyboard_end(napi_env env, napi_callback_info info) {
    napi_value args[2];
    size_t argc = 2;
    bool showing;
    uint32_t height;
    if (napi_get_cb_info(env, info, &argc, args, NULL, NULL) == napi_ok && argc == 2 &&
        napi_get_value_bool(env, args[0], &showing) == napi_ok &&
        napi_get_value_uint32(env, args[1], &height) == napi_ok) {
        stencil_ohos_keyboard_end(showing, height);
    }
    return NULL;
}

static napi_value window_focus(napi_env env, napi_callback_info info) {
    napi_value arg;
    size_t argc = 1;
    bool focused;
    if (napi_get_cb_info(env, info, &argc, &arg, NULL, NULL) == napi_ok && argc == 1 &&
        napi_get_value_bool(env, arg, &focused) == napi_ok) {
        stencil_ohos_window_focus(focused);
    }
    return NULL;
}

static bool path(napi_env env, napi_value value, char *buffer) {
    size_t len;
    return napi_get_value_string_utf8(env, value, NULL, 0, &len) == napi_ok &&
           len > 0 && len < PATH_MAX &&
           napi_get_value_string_utf8(env, value, buffer, PATH_MAX, &len) == napi_ok;
}

static napi_value network_changed(napi_env env, napi_callback_info info) {
    bool available;
    size_t count = 1;
    napi_value arg;
    if (napi_get_cb_info(env, info, &count, &arg, NULL, NULL) == napi_ok && count == 1 &&
        napi_get_value_bool(env, arg, &available) == napi_ok) {
        tern_ohos_network_changed(available);
    }
    return NULL;
}

static napi_value open_url(napi_env env, napi_callback_info info) {
    char uri[PATH_MAX];
    size_t count = 1;
    napi_value arg;
    if (napi_get_cb_info(env, info, &count, &arg, NULL, NULL) == napi_ok && count == 1 &&
        path(env, arg, uri)) {
        stencil_ohos_open_url(uri);
    }
    return NULL;
}

static napi_value receive_image(napi_env env, napi_callback_info info) {
    napi_value arg, result;
    size_t count = 1;
    int32_t fd;
    bool accepted = napi_get_cb_info(env, info, &count, &arg, NULL, NULL) == napi_ok && count == 1 &&
                    napi_get_value_int32(env, arg, &fd) == napi_ok && fd >= 0 && stencil_ohos_receive(fd);
    napi_get_boolean(env, accepted, &result);
    return result;
}

static napi_value push_enabled(napi_env env, napi_callback_info info) {
    char bundle[PATH_MAX];
    size_t count = 1;
    napi_value arg, result;
    bool enabled = napi_get_cb_info(env, info, &count, &arg, NULL, NULL) == napi_ok &&
        count == 1 && path(env, arg, bundle) && tern_ohos_push_enabled(bundle);
    napi_get_boolean(env, enabled, &result);
    return result;
}

static napi_value push_token(napi_env env, napi_callback_info info) {
    char token[PATH_MAX];
    size_t count = 2;
    napi_value args[2];
    int32_t status;
    if (napi_get_cb_info(env, info, &count, args, NULL, NULL) != napi_ok || count != 2 ||
        napi_get_value_int32(env, args[1], &status) != napi_ok) {
        napi_throw_type_error(env, NULL, "Expected a push registration status");
        return NULL;
    }
    bool valid = status == 0 && path(env, args[0], token);
    stencil_ohos_push_token(valid ? token : NULL, status);
    return NULL;
}

static napi_value clicked(napi_env env, napi_callback_info info) {
    char id[PATH_MAX];
    size_t count = 1;
    napi_value arg;
    if (napi_get_cb_info(env, info, &count, &arg, NULL, NULL) == napi_ok && count == 1 &&
        path(env, arg, id)) {
        stencil_ohos_clicked(id);
    }
    return NULL;
}

static napi_value init(napi_env env, napi_callback_info info) {
    napi_value args[3];
    size_t argc = 3;
    char files[PATH_MAX], cache[PATH_MAX];
    if (napi_get_cb_info(env, info, &argc, args, NULL, NULL) != napi_ok || argc != 3 ||
        !path(env, args[0], files) || !path(env, args[1], cache) || !bind_services(env, args[2])) {
        napi_throw_type_error(env, NULL, "Expected files and cache directories");
        return NULL;
    }
    tern_ohos_init(files, cache);
    return NULL;
}

static napi_value locale(napi_env env, napi_callback_info info) {
    napi_value args[2];
    size_t count = 2;
    char language[PATH_MAX];
    bool clock24;
    if (napi_get_cb_info(env, info, &count, args, NULL, NULL) == napi_ok && count == 2 &&
        path(env, args[0], language) && napi_get_value_bool(env, args[1], &clock24) == napi_ok) {
        stencil_ohos_locale(language, clock24);
    }
    return NULL;
}

static napi_value origin(napi_env env, napi_callback_info info) {
    napi_value args[2];
    size_t count = 2;
    int32_t x, y;
    if (napi_get_cb_info(env, info, &count, args, NULL, NULL) == napi_ok && count == 2 &&
        napi_get_value_int32(env, args[0], &x) == napi_ok && napi_get_value_int32(env, args[1], &y) == napi_ok) {
        stencil_ohos_origin(x, y);
    }
    return NULL;
}

static napi_value config(napi_env env, napi_callback_info info) {
    napi_value args[3];
    size_t argc = 3;
    double density, scale;
    bool dark;
    if (napi_get_cb_info(env, info, &argc, args, NULL, NULL) != napi_ok || argc != 3 ||
        napi_get_value_double(env, args[0], &density) != napi_ok ||
        napi_get_value_double(env, args[1], &scale) != napi_ok ||
        napi_get_value_bool(env, args[2], &dark) != napi_ok) {
        napi_throw_type_error(env, NULL, "Expected density, font scale and color mode");
        return NULL;
    }
    stencil_ohos_config(density, scale, dark);
    return NULL;
}

static napi_value set_accessibility(napi_env env, napi_callback_info info) {
    napi_value arg;
    size_t count = 1;
    bool enabled;
    if (napi_get_cb_info(env, info, &count, &arg, NULL, NULL) == napi_ok && count == 1 &&
        napi_get_value_bool(env, arg, &enabled) == napi_ok) {
        accessibility_enabled(enabled);
    }
    return NULL;
}

static napi_value foreground(napi_env env, napi_callback_info info) {
    napi_value arg;
    size_t argc = 1;
    bool active;
    if (napi_get_cb_info(env, info, &argc, &arg, NULL, NULL) != napi_ok || argc != 1 ||
        napi_get_value_bool(env, arg, &active) != napi_ok) {
        napi_throw_type_error(env, NULL, "Expected foreground state");
        return NULL;
    }
    stencil_ohos_foreground(active);
    accessibility_foreground(active);
    return NULL;
}

static napi_value insets(napi_env env, napi_callback_info info) {
    napi_value args[5];
    size_t argc = 5;
    uint32_t px[5];
    if (napi_get_cb_info(env, info, &argc, args, NULL, NULL) != napi_ok || argc != 5) {
        napi_throw_type_error(env, NULL, "Expected four safe area insets and keyboard height");
        return NULL;
    }
    for (size_t i = 0; i < argc; ++i) {
        if (napi_get_value_uint32(env, args[i], &px[i]) != napi_ok) {
            napi_throw_type_error(env, NULL, "Expected pixels");
            return NULL;
        }
    }
    stencil_ohos_insets(px[0], px[1], px[2], px[3], px[4]);
    return NULL;
}

static napi_value low_memory(napi_env env, napi_callback_info info) {
    stencil_ohos_low_memory();
    return NULL;
}

static napi_value back(napi_env env, napi_callback_info info) {
    napi_value result;
    napi_get_boolean(env, stencil_ohos_back(), &result);
    return result;
}

static napi_value register_entry(napi_env env, napi_value exports) {
    static OH_NativeXComponent_Callback callbacks = {
        .OnSurfaceCreated = surface_created,
        .OnSurfaceChanged = surface_changed,
        .OnSurfaceDestroyed = surface_destroyed,
        .DispatchTouchEvent = touch,
    };
    napi_value object;
    bool has_component;
    if (napi_has_named_property(env, exports, OH_NATIVE_XCOMPONENT_OBJ, &has_component) != napi_ok) {
        return NULL;
    }
    if (has_component) {
        void *component;
        if (napi_get_named_property(env, exports, OH_NATIVE_XCOMPONENT_OBJ, &object) != napi_ok ||
            napi_unwrap(env, object, &component) != napi_ok ||
            OH_NativeXComponent_RegisterCallback(component, &callbacks) != 0 ||
            OH_NativeXComponent_SetNeedSoftKeyboard(component, true) != 0) {
            napi_throw_error(env, NULL, "Could not register Tern XComponent");
            return NULL;
        }
    }
    static bool edit = true;
    const napi_property_descriptor methods[] = {
        { .utf8name = "key", .method = key },
        { .utf8name = "windowFocus", .method = window_focus },
        { .utf8name = "keyboard", .method = keyboard },
        { .utf8name = "keyboardEnd", .method = keyboard_end },
        { .utf8name = "origin", .method = origin },
        { .utf8name = "lowMemory", .method = low_memory },
        { .utf8name = "locale", .method = locale },
        { .utf8name = "edit", .method = answered, .data = &edit },
        { .utf8name = "init", .method = init },
        { .utf8name = "stop", .method = unbind_services },
        { .utf8name = "networkChanged", .method = network_changed },
        { .utf8name = "openUrl", .method = open_url },
        { .utf8name = "receive", .method = receive_image },
        { .utf8name = "pushEnabled", .method = push_enabled },
        { .utf8name = "pushToken", .method = push_token },
        { .utf8name = "clicked", .method = clicked },
        { .utf8name = "picked", .method = picked },
        { .utf8name = "answer", .method = answered },
        { .utf8name = "config", .method = config },
        { .utf8name = "accessibility", .method = set_accessibility },
        { .utf8name = "foreground", .method = foreground },
        { .utf8name = "insets", .method = insets },
        { .utf8name = "back", .method = back },
    };
    if (napi_define_properties(env, exports, sizeof(methods) / sizeof(methods[0]), methods) != napi_ok) {
        napi_throw_error(env, NULL, "Could not export Tern methods");
        return NULL;
    }
    return exports;
}

NAPI_MODULE(entry, register_entry)
