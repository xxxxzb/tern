#include "accessibility.h"
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    int32_t id, parent, rect[4], actions, anchor, cursor;
    bool enabled, focused, reader, editable, password, selected, checkable, checked;
    const char *component, *label, *value, *hint;
    int64_t *children;
    int32_t count;
} Element;

typedef bool (*Append)(void *, const Element *);
void stencil_ohos_a11y_activate(uint64_t instance);
bool stencil_ohos_a11y_query(uint64_t instance, int64_t id, int32_t kind, int32_t param, const char *text,
                             void *context, Append append);
bool stencil_ohos_a11y_action(uint64_t instance, int64_t id, int32_t action, const char *text,
                              int32_t anchor, int32_t focus);

#define ACTION(name) ARKUI_ACCESSIBILITY_NATIVE_ACTION_TYPE_##name
#define SET(name, ...) OH_ArkUI_AccessibilityElementInfoSet##name(info, __VA_ARGS__)

static bool fill(void *context, const Element *node) {
    ArkUI_AccessibilityElementInfo *info = context;
    if (!info) return false;
    static const ArkUI_Accessibility_ActionType types[] = {
        ACTION(CLICK), ACTION(LONG_CLICK), ACTION(GAIN_ACCESSIBILITY_FOCUS), ACTION(CLEAR_ACCESSIBILITY_FOCUS),
        ACTION(SCROLL_FORWARD), ACTION(SCROLL_BACKWARD), ACTION(SELECT_TEXT), ACTION(SET_TEXT), ACTION(SET_CURSOR_POSITION)
    };
    ArkUI_AccessibleAction ops[sizeof(types) / sizeof(types[0])];
    int32_t count = 0;
    for (size_t i = 0; i < sizeof(types) / sizeof(types[0]); ++i) {
        if (node->actions & types[i]) ops[count++] = (ArkUI_AccessibleAction){types[i], ""};
    }
    ArkUI_AccessibleRect rect = {node->rect[0], node->rect[1], node->rect[2], node->rect[3]};
    bool focusable = node->actions & (ACTION(GAIN_ACCESSIBILITY_FOCUS) | ACTION(CLEAR_ACCESSIBILITY_FOCUS));
    if (SET(ElementId, node->id) || SET(ParentId, node->parent) || SET(ComponentType, node->component) ||
        SET(ScreenRect, &rect) || (node->count && SET(ChildNodeIds, node->count, node->children)) ||
        (count && SET(OperationActions, count, ops))) return false;
    SET(Visible, true);
    SET(Enabled, node->enabled);
    SET(Focusable, focusable);
    SET(Focused, node->focused);
    SET(AccessibilityFocused, node->reader);
    SET(AccessibilityLevel, focusable ? "yes" : "no");
    SET(Selected, node->selected);
    SET(Checkable, node->checkable);
    SET(Checked, node->checked);
    SET(Clickable, (node->actions & ACTION(CLICK)) != 0);
    SET(LongClickable, (node->actions & ACTION(LONG_CLICK)) != 0);
    SET(Scrollable, (node->actions & (ACTION(SCROLL_FORWARD) | ACTION(SCROLL_BACKWARD))) != 0);
    SET(Editable, node->editable);
    SET(IsPassword, node->password);
    if (*node->label) SET(AccessibilityText, node->label);
    if (*node->value) SET(Contents, node->value);
    if (*node->hint) SET(HintText, node->hint);
    if (node->cursor >= 0) {
        SET(SelectedTextStart, node->anchor < node->cursor ? node->anchor : node->cursor);
        SET(SelectedTextEnd, node->anchor > node->cursor ? node->anchor : node->cursor);
    }
    return true;
}

static bool append(void *list, const Element *node) {
    return fill(OH_ArkUI_AddAndGetAccessibilityElementInfo(list), node);
}

static bool cursor(void *index, const Element *node) {
    if (node->cursor < 0) return false;
    *(int32_t *)index = node->cursor;
    return true;
}

static uint64_t token(const char *name) {
    return name ? strtoull(name, NULL, 10) : 0;
}

static int32_t result(bool ok) {
    return ok ? ARKUI_ACCESSIBILITY_NATIVE_RESULT_SUCCESSFUL : ARKUI_ACCESSIBILITY_NATIVE_RESULT_FAILED;
}

static int32_t by_id(const char *name, int64_t id, ArkUI_AccessibilitySearchMode mode,
                     int32_t request, ArkUI_AccessibilityElementInfoList *list) {
    (void)request;
    return result(list && stencil_ohos_a11y_query(token(name), id, 0, mode, NULL, list, append));
}

static int32_t by_text(const char *name, int64_t id, const char *text, int32_t request,
                       ArkUI_AccessibilityElementInfoList *list) {
    (void)request;
    return result(list && text && stencil_ohos_a11y_query(token(name), id, 1, 0, text, list, append));
}

static int32_t focused(const char *name, int64_t id, ArkUI_AccessibilityFocusType type,
                       int32_t request, ArkUI_AccessibilityElementInfo *info) {
    (void)request;
    return result(info && stencil_ohos_a11y_query(token(name), id, 2, type, NULL, info, fill));
}

static int32_t next_focus(const char *name, int64_t id, ArkUI_AccessibilityFocusMoveDirection direction,
                          int32_t request, ArkUI_AccessibilityElementInfo *info) {
    (void)request;
    return result(info && stencil_ohos_a11y_query(token(name), id, 3, direction, NULL, info, fill));
}

static int32_t position(const char *name, int64_t id, int32_t request, int32_t *index) {
    (void)request;
    return result(index && stencil_ohos_a11y_query(token(name), id, 0, 0, NULL, index, cursor));
}

static int32_t clear_focus(const char *name) {
    return result(stencil_ohos_a11y_action(token(name), -1, ACTION(CLEAR_ACCESSIBILITY_FOCUS), NULL, 0, 0));
}

static const char *argument(ArkUI_AccessibilityActionArguments *args, const char *key) {
    char *value = NULL;
    return args && OH_ArkUI_FindAccessibilityActionArgumentByKey(args, key, &value) == 0 ? value : NULL;
}

static int32_t offset(const char *value) {
    if (!value || !*value || strspn(value, "0123456789") != strlen(value)) return -1;
    uint64_t n = strtoull(value, NULL, 10);
    return n <= INT32_MAX ? (int32_t)n : -1;
}

static int32_t execute(const char *name, int64_t id, ArkUI_Accessibility_ActionType action,
                       ArkUI_AccessibilityActionArguments *args, int32_t request) {
    (void)request;
    int32_t anchor = 0, focus = 0;
    const char *text = NULL;
    if (action == ACTION(SET_TEXT)) {
        text = argument(args, "setText");
        if (!text) return ARKUI_ACCESSIBILITY_NATIVE_RESULT_BAD_PARAMETER;
    } else if (action == ACTION(SET_CURSOR_POSITION)) {
        anchor = focus = offset(argument(args, "offset"));
    } else if (action == ACTION(SELECT_TEXT)) {
        int32_t begin = offset(argument(args, "selectTextBegin"));
        int32_t end = offset(argument(args, "selectTextEnd"));
        const char *forward = argument(args, "selectTextInForward");
        bool reverse = forward && (!strcmp(forward, "false") || !strcmp(forward, "0"));
        anchor = reverse ? end : begin;
        focus = reverse ? begin : end;
    }
    return result(anchor >= 0 && focus >= 0 && stencil_ohos_a11y_action(token(name), id, action, text, anchor, focus));
}

// Only the ArkUI thread touches the XComponent-owned provider. Synchronous
// callbacks above use the registration token, never a borrowed native handle.
static ArkUI_AccessibilityProvider *provider;
static OH_NativeXComponent *owner;
static void *surface;
static uint64_t generation, active;
static bool foreground, enabled;

static void refresh(void) {
    uint64_t next = provider && foreground && enabled ? generation : 0;
    if (next != active) {
        active = next;
        stencil_ohos_a11y_activate(active);
    }
}

void accessibility_foreground(bool value) {
    foreground = value;
    refresh();
}

void accessibility_enabled(bool value) {
    enabled = value;
    refresh();
}

void accessibility_attach(OH_NativeXComponent *component, void *window, ArkUI_AccessibilityProvider *handle) {
    static ArkUI_AccessibilityProviderCallbacksWithInstance callbacks = {
        .findAccessibilityNodeInfosById = by_id,
        .findAccessibilityNodeInfosByText = by_text,
        .findFocusedAccessibilityNode = focused,
        .findNextFocusAccessibilityNode = next_focus,
        .executeAccessibilityAction = execute,
        .clearFocusedFocusAccessibilityNode = clear_focus,
        .getAccessibilityNodeCursorPosition = position,
    };
    if (provider && component == owner && window == surface) return;
    provider = NULL;
    refresh();
    char name[24];
    snprintf(name, sizeof(name), "%" PRIu64, ++generation);
    owner = component;
    surface = window;
    if (handle &&
        OH_ArkUI_AccessibilityProviderRegisterCallbackWithInstance(name, handle, &callbacks) == 0) {
        provider = handle;
    }
    refresh();
}

void accessibility_detach(OH_NativeXComponent *component, void *window) {
    if (component == owner && window == surface) {
        provider = NULL;
        owner = NULL;
        surface = NULL;
        refresh();
    }
}

static void sent(int32_t status) {
    (void)status;
}

void accessibility_event(const char *instance, const char *id, const char *event) {
    if (!active || active != token(instance)) return;
    ArkUI_AccessibilityElementInfo *info = OH_ArkUI_CreateAccessibilityElementInfo();
    ArkUI_AccessibilityEventInfo *message = OH_ArkUI_CreateAccessibilityEventInfo();
    ArkUI_AccessibilityEventType type = ARKUI_ACCESSIBILITY_NATIVE_EVENT_TYPE_PAGE_CONTENT_UPDATE;
    if (!strcmp(event, "click")) type = ARKUI_ACCESSIBILITY_NATIVE_EVENT_TYPE_CLICKED;
    if (!strcmp(event, "long")) type = ARKUI_ACCESSIBILITY_NATIVE_EVENT_TYPE_LONG_CLICKED;
    if (!strcmp(event, "scroll")) type = ARKUI_ACCESSIBILITY_NATIVE_EVENT_TYPE_SCROLLED;
    if (!strcmp(event, "text")) type = ARKUI_ACCESSIBILITY_NATIVE_EVENT_TYPE_TEXT_UPDATE;
    if (!strcmp(event, "selected")) type = ARKUI_ACCESSIBILITY_NATIVE_EVENT_TYPE_SELECTED;
    if (!strcmp(event, "focus")) type = ARKUI_ACCESSIBILITY_NATIVE_EVENT_TYPE_ACCESSIBILITY_FOCUSED;
    if (!strcmp(event, "clear")) type = ARKUI_ACCESSIBILITY_NATIVE_EVENT_TYPE_ACCESSIBILITY_FOCUS_CLEARED;
    if (info && message && stencil_ohos_a11y_query(active, strtoll(id, NULL, 10), 0, 0, NULL, info, fill) &&
        OH_ArkUI_AccessibilityEventSetEventType(message, type) == 0 &&
        OH_ArkUI_AccessibilityEventSetElementInfo(message, info) == 0) {
        OH_ArkUI_SendAccessibilityAsyncEvent(provider, message, sent);
    }
    if (message) OH_ArkUI_DestoryAccessibilityEventInfo(message);
    if (info) OH_ArkUI_DestoryAccessibilityElementInfo(info);
}
