package main

import "fmt"

func main() {
	fmt.Println(Double(2))
}

// Double gives twice a number.
func Double(n int) int {
	return n * 2
}
