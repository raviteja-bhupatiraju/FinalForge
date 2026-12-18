package broker

import (
	"context"
	"errors"
	"sync"

	"github.com/acme/pubsub/codec"
	"github.com/acme/pubsub/transport"
)

var ErrClosed = errors.New("broker closed")

type Options struct {
	Buffer     int
	Codec      codec.Codec
	Transport  transport.Transport
	Middleware []Middleware
	OnError    func(error)
}

type Broker struct {
	mu     sync.RWMutex
	opts   Options
	subs   map[Topic][]*subscription
	queue  chan *Message
	done   chan struct{}
	stats  *Stats
	filter Filter
}

type subscription struct {
	id      int
	topic   Topic
	handler Handler
	filter  Filter
	broker  *Broker
}

type Stats struct {
	sync.Mutex
	Published  uint64
	Delivered  uint64
	Dropped    uint64
	perTopic   map[Topic]*topicStats
}

type topicStats struct {
	count int
	last  *Message
}

func New(opts Options) *Broker {
	return &Broker{opts: opts, subs: map[Topic][]*subscription{}, queue: make(chan *Message, opts.Buffer), done: make(chan struct{}), stats: &Stats{}}
}

func (b *Broker) Publish(ctx context.Context, m *Message) error {
	select {
	case b.queue <- m:
		return nil
	case <-b.done:
		return ErrClosed
	}
}

func (b *Broker) Subscribe(t Topic, h Handler, f ...Filter) (Subscriber, error) {
	return nil, nil
}

func (b *Broker) Use(mw ...Middleware) { b.opts.Middleware = append(b.opts.Middleware, mw...) }

func (b *Broker) Stats() Stats { return *b.stats }

func (s *subscription) Handle(ctx context.Context, m *Message) error { return s.handler.Handle(ctx, m) }
func (s *subscription) Topics() []Topic                               { return []Topic{s.topic} }
func (s *subscription) Close() error                                  { return nil }
