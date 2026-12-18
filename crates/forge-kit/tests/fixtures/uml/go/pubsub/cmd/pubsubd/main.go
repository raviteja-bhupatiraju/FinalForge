package main

import (
	"github.com/acme/pubsub/broker"
	"github.com/acme/pubsub/transport"
)

type daemon struct {
	b   *broker.Broker
	tr  transport.Transport
	cfg config
}

type config struct {
	Addr    string
	Workers int
}

func main() { _ = daemon{} }
