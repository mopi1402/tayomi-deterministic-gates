package main

import "fmt"

func main() {
	fmt.Println(Greeting("cli"))
}

// Greeting greets someone by name.
func Greeting(name string) string {
	return "Hello, " + name
}
