package transport

import (
	"io"
	"net"
	"net/http"
	"sync"
)

type Transport interface {
	io.Closer
	Send(topic string, payload []byte) error
	Recv() <-chan []byte
}

type TCP struct {
	conn net.Conn
	mu   sync.Mutex
	in   chan []byte
}

type HTTP struct {
	*http.Client
	BaseURL string
	Headers http.Header
}

type Loopback struct {
	ch chan []byte
}

type Multi struct {
	targets []Transport
	primary Transport
}

func (t *TCP) Send(topic string, payload []byte) error { return nil }
func (t *TCP) Recv() <-chan []byte                      { return t.in }
func (t *TCP) Close() error                             { return t.conn.Close() }
func (h *HTTP) Send(topic string, payload []byte) error { return nil }
func (h *HTTP) Recv() <-chan []byte                     { return nil }
func (h *HTTP) Close() error                            { return nil }
func (l Loopback) Send(topic string, payload []byte) error { l.ch <- payload; return nil }
func (l Loopback) Recv() <-chan []byte                  { return l.ch }
func (l Loopback) Close() error                         { return nil }
func (m *Multi) Send(topic string, payload []byte) error { return nil }
func (m *Multi) Recv() <-chan []byte                    { return m.primary.Recv() }
func (m *Multi) Close() error                           { return nil }
