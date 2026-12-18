package auth

import (
	"context"

	"example.org/plugins/core"
)

type Plugin struct {
	core.BasePlugin
	users  map[string]*User
	tokens TokenStore
	ttl    int
}

type User struct {
	Name  string
	Roles []Role
}

type Role string

type TokenStore interface {
	Put(token string, u *User)
	Get(token string) (*User, bool)
}

type memStore struct{ m map[string]*User }

func (s *memStore) Put(t string, u *User)         { s.m[t] = u }
func (s *memStore) Get(t string) (*User, bool)    { u, ok := s.m[t]; return u, ok }

type Factory struct{}

func (Factory) NewPlugin(cfg core.Config) (core.Plugin, error) { return &Plugin{tokens: &memStore{}}, nil }
func (Factory) NewHealthCheck(p core.Plugin) core.HealthChecker { return healthCheck{p: p} }
func (Factory) Kind() string                                     { return "auth" }

type healthCheck struct{ p core.Plugin }

func (h healthCheck) Check(ctx context.Context) core.Status { return core.StatusOK }
