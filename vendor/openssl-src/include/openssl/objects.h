/* WhatNext Windows CNG provider (see opensslv.h). */
#ifndef WHATNEXT_SHIM_OBJECTS_H
#define WHATNEXT_SHIM_OBJECTS_H

#ifdef __cplusplus
extern "C" {
#endif

/* Short name for a NID. The shim knows the one cipher it
 * implements (AES-256-CBC, NID 427) and answers "UNDEF" for
 * everything else, as OpenSSL does for unknown NIDs. */
const char *OBJ_nid2sn(int nid);

#ifdef __cplusplus
}
#endif

#endif
