package main

import (
	"example.org/plugins/core"
	"example.org/plugins/plugins/auth"
	"example.org/plugins/plugins/metrics"
	"example.org/plugins/registry"
)

type host struct {
	reg *registry.Registry
	log core.Logger
	cfg map[string]string
}

func (h *host) Logger() core.Logger                       { return h.log }
func (h *host) Config(k string) (string, bool)            { v, ok := h.cfg[k]; return v, ok }
func (h *host) Service(n string) (any, error)             { return nil, nil }
func (h *host) Register(p core.Plugin) error              { return nil }

var _ = auth.Factory{}
var _ = metrics.Factory{}

func main() {}
