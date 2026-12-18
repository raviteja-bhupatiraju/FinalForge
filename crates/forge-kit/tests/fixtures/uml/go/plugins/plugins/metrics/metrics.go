package metrics

import (
	"context"
	"sync/atomic"

	"example.org/plugins/core"
)

type Counter struct {
	n    atomic.Int64
	name string
}

type Gauge struct {
	v    atomic.Value
	name string
}

type Plugin struct {
	*core.BasePlugin
	counters map[string]*Counter
	gauges   []Gauge
	sink     Sink
}

type Sink interface {
	Emit(name string, value float64)
}

type Factory struct{ sink Sink }

func (f *Factory) NewPlugin(cfg core.Config) (core.Plugin, error) { return &Plugin{sink: f.sink}, nil }
func (f *Factory) NewHealthCheck(p core.Plugin) core.HealthChecker { return nil }
func (f *Factory) Kind() string                                    { return "metrics" }
func (p *Plugin) Init(ctx context.Context, h core.Host) error      { return nil }
