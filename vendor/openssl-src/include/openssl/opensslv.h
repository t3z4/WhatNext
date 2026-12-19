/*
 * WhatNext Windows CNG provider: the OpenSSL API surface that
 * SQLCipher's bundled amalgamation calls, implemented over
 * Windows CNG (bcrypt) in vendor/openssl-src/src/shim.c.
 *
 * This is not OpenSSL and no OpenSSL code or library is present
 * in a Windows build. OPENSSL_VERSION_NUMBER below declares
 * only the API level the shim implements (the 1.1.1 surface:
 * HMAC_CTX, EVP_Cipher*, PKCS5_PBKDF2_HMAC, RAND_bytes), which
 * is what SQLCipher and the openssl-sys build script branch on.
 * The provider version string SQLCipher reports at runtime
 * (PRAGMA cipher_provider_version) names the shim honestly.
 */
#ifndef WHATNEXT_SHIM_OPENSSLV_H
#define WHATNEXT_SHIM_OPENSSLV_H

#define OPENSSL_VERSION_NUMBER 0x10101000L
#define OPENSSL_VERSION_TEXT \
    "WhatNext CNG provider (SQLCipher OpenSSL API shim, no OpenSSL)"

#endif
