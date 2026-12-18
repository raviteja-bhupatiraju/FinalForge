package registry

import (
	"fmt"
	"sort"
	"sync"

	"example.org/plugins/core"
)

type Registry struct {
	mu        sync.RWMutex
	factories map[string]core.Factory
	plugins   map[string]core.Plugin
	order     []string
	hooks     *core.Hooks
	host      core.Host
}

type Option func(*Registry)

func New(opts ...Option) *Registry {
	r := &Registry{factories: map[string]core.Factory{}}
	for _, o := range opts {
		o(r)
	}
	return r
}

func (r *Registry) Register(f core.Factory) error {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.factories[f.Kind()] = f
	return nil
}

func (r *Registry) Create(kind string, cfg core.Config) (core.Plugin, error) {
	f, ok := r.factories[kind]
	if !ok {
		return nil, fmt.Errorf("unknown kind %q", kind)
	}
	return f.NewPlugin(cfg)
}

func (r *Registry) Kinds() []string {
	var ks []string
	for k := range r.factories {
		ks = append(ks, k)
	}
	sort.Strings(ks)
	return ks
}

type sortable []core.Plugin

func (s sortable) Len() int           { return len(s) }
func (s sortable) Less(i, j int) bool { return s[i].Name() < s[j].Name() }
func (s sortable) Swap(i, j int)      { s[i], s[j] = s[j], s[i] }
