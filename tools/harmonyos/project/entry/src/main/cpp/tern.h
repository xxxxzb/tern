#pragma once

#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

// Borrowed UTF-8 strings. Copy before returning.
void tern_ohos_init(const char *files_dir, const char *cache_dir);
void stencil_ohos_bind(bool (*dispatch)(const char *, const char *const *, size_t));
void stencil_ohos_open_url(const char *url);
void stencil_ohos_clicked(const char *id);
bool stencil_ohos_pending(uint64_t id);
void stencil_ohos_cancel(uint64_t id);
void stencil_ohos_camera_reply(uint64_t id, bool granted);
void tern_ohos_network_changed(bool available);
void stencil_ohos_edit(uint64_t id, int32_t index);
void stencil_ohos_answer(uint64_t id, int32_t index);
void stencil_ohos_picked(uint64_t id, const char *const *names, const int32_t *fds, size_t len);
void stencil_ohos_locale(const char *language, bool clock24);
void stencil_ohos_origin(int32_t x, int32_t y);
void stencil_ohos_config(float density, float font_scale, bool dark);
void stencil_ohos_foreground(bool active);
// Physical pixels. Keyboard overlaps the bottom safe area, use max(bottom, keyboard).
void stencil_ohos_insets(uint32_t left, uint32_t top, uint32_t right, uint32_t bottom, uint32_t keyboard);

// Retain the borrowed OHNativeWindow before returning from the create callback.
void stencil_ohos_surface_created(void *window, uint32_t width, uint32_t height);
void stencil_ohos_surface_changed(void *window, uint32_t width, uint32_t height);
void stencil_ohos_surface_destroyed(void *window);

// XComponent down=0, up=1, move=2, cancel=3. Local pixels, monotonic nanoseconds.
typedef struct { int32_t id; float x, y; } TouchPoint;
void stencil_ohos_touch(void *window, int32_t action, const TouchPoint *points, size_t count, int64_t time_ns);
// Native XComponent key code and ArkUI modifier bits (Ctrl=1, Shift=2, Alt=4, Fn=8).
bool stencil_ohos_key(int32_t code, bool down, uint64_t modifiers, bool caps);
bool stencil_ohos_back(void);

#ifdef __cplusplus
}
#endif
