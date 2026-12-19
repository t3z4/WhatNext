/* WhatNext Windows CNG provider (see opensslv.h). */
#ifndef WHATNEXT_SHIM_CRYPTO_H
#define WHATNEXT_SHIM_CRYPTO_H

#include <stddef.h>
#include <openssl/opensslv.h>

#ifdef __cplusplus
extern "C" {
#endif

/* OpenSSL_version() type selector for the version string. */
#define OPENSSL_VERSION 0

const char *OpenSSL_version(int type);
void *OPENSSL_malloc(size_t size);
void OPENSSL_free(void *ptr);

#ifdef __cplusplus
}
#endif

#endif
