// erc-goldens writes bitwrap-io's Solidity output (Generate and
// GenerateProduction) for every erc template, plus each schema's JSON.
package main

import (
	"encoding/json"
	"os"
	"path/filepath"

	"github.com/stackdump/bitwrap-io/erc"
	"github.com/stackdump/bitwrap-io/internal/metamodel"
	"github.com/stackdump/bitwrap-io/solidity"
)

func main() {
	out := os.Args[1]
	os.MkdirAll(out, 0o755)
	schemas := map[string]*metamodel.Schema{
		"ERC20":    erc.NewERC020("ERC20", "TKN", 18).Schema(),
		"ERC721":   erc.NewERC0721("ERC721", "NFT").Schema(),
		"ERC1155":  erc.NewERC01155("ERC1155").Schema(),
		"ERC4626":  erc.NewERC04626("ERC4626", "VLT").Schema(),
		"ERC5725":  erc.NewERC05725("ERC5725", "VEST", "0x0000000000000000000000000000000000000000").Schema(),
		"ZKPoll":   erc.NewVote("ZKPoll").Schema(),
		"Combined": erc.NewCombinedERC("Combined", "CMB", 18).Schema(),
	}
	for name, s := range schemas {
		os.WriteFile(filepath.Join(out, name+".sol"), []byte(solidity.Generate(s)), 0o644)
		os.WriteFile(filepath.Join(out, name+".production.sol"), []byte(solidity.GenerateProduction(s)), 0o644)
		j, _ := json.MarshalIndent(s, "", "  ")
		os.WriteFile(filepath.Join(out, name+".schema.json"), append(j, '\n'), 0o644)
	}
}
