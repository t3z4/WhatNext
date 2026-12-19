/* WhatNext Windows CNG provider (see opensslv.h). */
#ifndef WHATNEXT_SHIM_HMAC_H
#define WHATNEXT_SHIM_HMAC_H

#include <stddef.h>
#include <openssl/evp.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct hmac_ctx_st HMAC_CTX;

HMAC_CTX *HMAC_CTX_new(void);
void HMAC_CTX_free(HMAC_CTX *ctx);
int HMAC_Init_ex(HMAC_CTX *ctx, const void *key, int key_len,
                 const EVP_MD *md, ENGINE *engine);
int HMAC_Update(HMAC_CTX *ctx, const unsigned char *data, size_t len);
int HMAC_Final(HMAC_CTX *ctx, unsigned char *md, unsigned int *len);

#ifdef __cplusplus
}
#endif

#endif
