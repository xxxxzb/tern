#pragma once

#include <napi/native_api.h>
#include <stdbool.h>

void tern_ohos_init(const char *files, const char *cache, void (*on_failure)(void));
void tern_ohos_network_changed(bool available);
void stencil_ohos_set_scanner(bool (*request)(void));
bool stencil_ohos_open_url(const char *url);

bool register_remote(napi_env env, napi_value exports);
void release_scanner(void);
