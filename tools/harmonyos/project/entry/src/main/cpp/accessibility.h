#pragma once

#include <stdbool.h>
#include <arkui/native_interface_accessibility.h>

typedef struct OH_NativeXComponent OH_NativeXComponent;
void accessibility_attach(OH_NativeXComponent *component, void *window, ArkUI_AccessibilityProvider *handle);
void accessibility_detach(OH_NativeXComponent *component, void *window);
void accessibility_foreground(bool active);
void accessibility_enabled(bool enabled);
void accessibility_event(const char *instance, const char *id, const char *event);
