package broker

import (
	"context"
	"time"
)

// Topic names a stream of messages.
type Topic string

type Priority uint8

const (
	Low Priority = iota
	Normal
	High
	Urgent
)

type Header map[string][]string

type Message struct {
	ID        string
	Topic     Topic
	Payload   []byte
	Header    Header
	Priority  Priority
	CreatedAt time.Time
	ctx       context.Context
	ack       func() error
}

// Handler consumes messages.
type Handler interface {
	Handle(ctx context.Context, m *Message) error
}

// HandlerFunc adapts a function to Handler.
type HandlerFunc func(ctx context.Context, m *Message) error

func (f HandlerFunc) Handle(ctx context.Context, m *Message) error { return f(ctx, m) }

type Middleware func(Handler) Handler

type Subscriber interface {
	Handler
	Topics() []Topic
	Close() error
}

type Publisher interface {
	Publish(ctx context.Context, m *Message) error
}

type Filter interface {
	Match(m *Message) bool
}

func (m *Message) Ack() error { return m.ack() }
func (m *Message) Context() context.Context { return m.ctx }
func (p Priority) String() string { return [...]string{"low", "normal", "high", "urgent"}[p] }
