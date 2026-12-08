/*
 ============================================================================
 Name        : hev-socks5-client.h
 Author      : Heiher <r@hev.cc>
 Copyright   : Copyright (c) 2021 - 2024 hev
 Description : Socks5 Client
 ============================================================================
 */

#ifndef __HEV_SOCKS5_CLIENT_H__
#define __HEV_SOCKS5_CLIENT_H__

#include "hev-socks5.h"
#include "hev-socks5-proto.h"

#ifdef __cplusplus
extern "C" {
#endif

#define HEV_SOCKS5_CLIENT(p) ((HevSocks5Client *)p)
#define HEV_SOCKS5_CLIENT_CLASS(p) ((HevSocks5ClientClass *)p)
#define HEV_SOCKS5_CLIENT_TYPE (hev_socks5_client_class ())

typedef struct _HevSocks5Client HevSocks5Client;
typedef struct _HevSocks5ClientClass HevSocks5ClientClass;

struct _HevSocks5Client
{
    HevSocks5 base;

    struct
    {
        const char *user;
        const char *pass;
    } auth;

    /*
     * FreekTweak attribution extension: the local relay needs the original
     * TUN-side flow tuple to ask Android which UID owns the connection.
     * The upstream address alone is insufficient because mapped DNS may
     * replace the original fake destination IP with a host name.
     */
    HevSocks5Addr source_addr;
    HevSocks5Addr original_dest_addr;
    unsigned char has_source_addr;
    unsigned char has_original_dest_addr;
};

struct _HevSocks5ClientClass
{
    HevSocks5Class base;

    HevSocks5Addr *(*get_upstream_addr) (HevSocks5Client *self);
    int (*set_upstream_addr) (HevSocks5Client *self, HevSocks5Addr *addr);
};

HevObjectClass *hev_socks5_client_class (void);

int hev_socks5_client_construct (HevSocks5Client *self, HevSocks5Type type);

int hev_socks5_client_connect (HevSocks5Client *self, const char *addr,
                               int port);

int hev_socks5_client_handshake (HevSocks5Client *self, int pipeline);

void hev_socks5_client_set_auth (HevSocks5Client *self, const char *user,
                                 const char *pass);

void hev_socks5_client_set_attribution (HevSocks5Client *self,
                                        const HevSocks5Addr *source,
                                        const HevSocks5Addr *original_dest);

#ifdef __cplusplus
}
#endif

#endif /* __HEV_SOCKS5_CLIENT_H__ */
