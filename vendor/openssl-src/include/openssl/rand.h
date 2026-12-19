/* WhatNext Windows CNG provider (see opensslv.h). */
#ifndef WHATNEXT_SHIM_RAND_H
#define WHATNEXT_SHIM_RAND_H

#ifdef __cplusplus
extern "C" {
#endif

/* Fills buf with num cryptographically secure random bytes
 * from the Windows system RNG (BCryptGenRandom). Returns 1 on
 * success, 0 on failure, matching OpenSSL. */
int RAND_bytes(unsigned char *buf, int num);

/* Accepted and ignored: the Windows system RNG needs no
 * caller-supplied entropy, the same stance SQLCipher's
 * CommonCrypto provider takes on Apple platforms. */
void RAND_add(const void *buf, int num, double entropy);

#ifdef __cplusplus
}
#endif

#endif
