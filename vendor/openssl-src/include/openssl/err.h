/* WhatNext Windows CNG provider (see opensslv.h). The shim
 * keeps no error queue: failures are reported through the
 * return values SQLCipher already checks, so ERR_get_error
 * always reports an empty queue. */
#ifndef WHATNEXT_SHIM_ERR_H
#define WHATNEXT_SHIM_ERR_H

#ifdef __cplusplus
extern "C" {
#endif

unsigned long ERR_get_error(void);
char *ERR_error_string(unsigned long error, char *buf);

#ifdef __cplusplus
}
#endif

#endif
