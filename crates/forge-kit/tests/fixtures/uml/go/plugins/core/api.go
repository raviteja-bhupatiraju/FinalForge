package core

import "context"

// Plugin is the unit of extension.
type Plugin interface {
	Name() string
	Version() Version
	Init(ctx context.Context, host Host) error
	Shutdown() error
}

type Host interface {
	Logger() Logger
	Config(key string) (string, bool)
	Service(name string) (any, error)
	Register(p Plugin) error
}

type Logger interface {
	Infof(format string, args ...any)
	Errorf(format string, args ...any)
}

type Version struct {
	Major, Minor, Patch int
	Pre                 string
}

// Factory is the abstract factory of a plugin family.
type Factory interface {
	NewPlugin(cfg Config) (Plugin, error)
	NewHealthCheck(p Plugin) HealthChecker
	Kind() string
}

type HealthChecker interface {
	Check(ctx context.Context) Status
}

type Status int

const (
	StatusUnknown Status = iota
	StatusOK
	StatusDegraded
	StatusDown
)

type Config map[string]any

// BasePlugin is meant to be embedded.
type BasePlugin struct {
	name    string
	version Version
	host    Host
	status  Status
}

func (b *BasePlugin) Name() string        { return b.name }
func (b *BasePlugin) Version() Version    { return b.version }
func (b *BasePlugin) Init(ctx context.Context, h Host) error { b.host = h; return nil }
func (b *BasePlugin) Shutdown() error     { return nil }
func (s Status) String() string           { return "status" }

type Hooks struct {
	OnLoad   []func(Plugin)
	OnUnload []func(Plugin)
	byName   map[string][]func(Plugin)
}
