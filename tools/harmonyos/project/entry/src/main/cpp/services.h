#pragma once

#include <napi/native_api.h>

bool bind_services(napi_env env, napi_value callback);
napi_value unbind_services(napi_env env, napi_callback_info info);
napi_value camera_answered(napi_env env, napi_callback_info info);
napi_value answered(napi_env env, napi_callback_info info);
napi_value picked(napi_env env, napi_callback_info info);
